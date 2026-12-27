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
            .is_some_and(|world| world.of_wire(id).is_some_and(|e| world.shows(team, e)))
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
    pub fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {
        Self::new_with_waiting(setup, secrets, false)
    }

    /// Construct a new match whose interactive draft begins in `DraftPhase::Waiting`
    /// until the host invokes [`Self::begin_draft`] (used by network lobbies awaiting seats).
    pub fn new_waiting(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {
        Self::new_with_waiting(setup, secrets, true)
    }

    fn new_with_waiting(
        setup: &MatchSetup,
        secrets: &MatchSecrets,
        waiting: bool,
    ) -> Result<Self, SetupError> {
        match &setup.draft {
            DraftSetup::Fixed(picks) => {
                let cfg = setup.to_config_with_picks(secrets, picks.clone());
                let world = World::try_for_match(&cfg, cfg.rng()).map_err(SetupError::Config)?;
                Self::from_parts(
                    &cfg,
                    world,
                    &setup.delays,
                    setup.chat,
                    setup.disconnect_grace_ticks,
                )
            }
            DraftSetup::FixedAbilityDraft { picks, kits } => {
                let cfg = setup.to_config_with_picks(secrets, picks.clone());
                let world = World::new_ability_draft(&cfg, kits).map_err(SetupError::Config)?;
                Self::from_parts(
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
                Self::from_draft(setup, secrets, draft)
            }
            DraftSetup::CaptainsMode(timings) => {
                let draft = ActiveDraft::new_captains_mode(timings, secrets, waiting)
                    .map_err(SetupError::Draft)?;
                Self::from_draft(setup, secrets, draft)
            }
            DraftSetup::AbilityDraft(timings) => {
                let draft = ActiveDraft::new_ability_draft(timings, secrets, waiting)
                    .map_err(SetupError::Draft)?;
                Self::from_draft(setup, secrets, draft)
            }
        }
    }

    fn from_draft(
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
    pub fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: SeatChat,
    ) -> Result<Self, SetupError> {
        let world = World::try_for_match(cfg, cfg.rng()).map_err(SetupError::Config)?;
        Self::from_parts(cfg, world, delays, chat, None)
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
        Self::from_parts(cfg, world, delays, chat, None)
    }

    fn from_parts(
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
            Some(kits) => World::new_ability_draft(&cfg, &kits),
            None => World::try_for_match(&cfg, cfg.rng()),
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
    #[cfg(any(test, feature = "unstable", feature = "test-support"))]
    pub(crate) fn entity_named(&self, team: Team, handle: EntityId) -> Option<crate::game::Entity> {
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

    #[cfg(test)]
    pub(crate) fn test_world(&self) -> &World {
        self.world.as_deref().expect("world spawned")
    }

    #[cfg(test)]
    pub(crate) fn test_world_mut(&mut self) -> &mut World {
        self.world.as_deref_mut().expect("world spawned")
    }

    #[cfg(test)]
    pub(crate) fn pooled_units(&self) -> usize {
        self.projection.pooled_units()
    }

    #[cfg(test)]
    pub(crate) fn give_and_advance_for_test(&mut self, cmd: Command, seen: u32) {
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

    #[cfg(test)]
    pub(crate) fn extra_ordinary_sights_for_test(&self) -> Vec<dotaoss_core::vision::ExtraSight> {
        self.world
            .as_deref()
            .map_or_else(Vec::new, World::extra_ordinary_sights_for_test)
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
                slot: SlotId::new(i as u8).expect("slot fits"),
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
            disconnect_grace_ticks: None,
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

    fn duel_seats() -> Vec<crate::DraftSeat> {
        vec![
            crate::DraftSeat::player(SlotId::of::<0>(), Team::Radiant),
            crate::DraftSeat::player(SlotId::of::<1>(), Team::Dire),
        ]
    }

    fn all_pick_duel() -> Match {
        duel(DraftSetup::AllPick(AllPickTimings {
            seats: duel_seats(),
            allowed_heroes: None,
            same_heroes: true,
            forced_hero: None,
            default_hero: None,
            select_ticks: 30,
            penalty_ticks: 0,
            strategy_ticks: 0,
        }))
    }

    /// A match of two about to be drafted, on a released server.
    fn duel(draft: DraftSetup) -> Match {
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::SoloMid),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft,
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut game = Match::new(&setup, &MatchSecrets::from_seed(7)).expect("a duel to draft");
        game.drifts.as_released();
        game
    }

    fn drafted(picks: Vec<Pick>, kits: Option<Vec<DraftedKit>>) -> DraftComplete {
        DraftComplete {
            picks,
            kits,
            gold_lost: Vec::new(),
            cm_draft: None,
        }
    }

    #[test]
    fn an_ability_draft_with_nothing_left_to_pick_ends_and_cancels_the_match() {
        let mut timings = crate::AdTimings::standard(duel_seats());
        timings.config.pick_timeout_ticks = 1;
        timings.strategy_ticks = 0;
        let mut run_dry = duel(DraftSetup::AbilityDraft(timings.clone()));
        let draft = run_dry.draft.as_deref_mut().expect("a draft");
        draft.test_ability_session().test_take_all();
        let mut whole = duel(DraftSetup::AbilityDraft(timings));
        for _ in 0..20 {
            run_dry.step();
            whole.step();
        }
        assert!(run_dry.is_cancelled());
        assert_eq!(run_dry.drifts(), 1);
        assert!(run_dry.outcome().is_some_and(|end| end.winner.is_none()));
        assert!(!whole.is_cancelled());
        assert!(whole.sim_tick().is_some(), "as many turns draft a duel");
        assert_eq!(whole.drifts(), 0);
    }

    #[test]
    fn a_match_tells_how_often_each_kind_of_order_drifted() {
        let mut game = all_pick_duel();
        while game.world.is_none() {
            game.step();
            assert!(game.tick().index() < 100, "a duel is drafted by then");
        }
        assert_eq!(game.drifts_by_order(), std::collections::BTreeMap::new());
        let world = game.test_world_mut();
        world.drifts.as_released();
        for label in ["buy", "move", "buy"] {
            let tag = crate::game::OrderTag {
                giver: SlotId::of::<0>(),
                seq: 1,
                label,
            };
            world.with_order_in_hand(tag, |world| world.note_drift(Drift::STALE));
        }
        world.note_drift(Drift::STALE);
        game.drifts.note(Drift::STALE, 0);
        let told = game.drifts_by_order();
        assert_eq!(told, [("buy", 2), ("move", 1), ("none", 2)].into());
        assert_eq!(told.values().sum::<u64>(), game.drifts());
    }

    #[test]
    fn a_draft_no_match_can_be_made_of_cancels_the_match() {
        let duel: Vec<Pick> = [(0, Team::Radiant), (1, Team::Dire)]
            .map(|(slot, team)| Pick {
                slot: SlotId::new(slot).expect("a seat"),
                team,
                hero: HeroId::SVEN,
            })
            .to_vec();
        for (what, done) in [
            ("a seat without a hero", drafted(duel[..1].to_vec(), None)),
            ("no seat with a hero", drafted(Vec::new(), None)),
            ("no kits", drafted(duel.clone(), Some(Vec::new()))),
        ] {
            let mut game = all_pick_duel();
            assert!(!game.spawn_from_draft(done), "{what}");
            assert!(game.is_cancelled(), "{what}");
            assert_eq!(game.drifts(), 1, "{what}");
            assert!(game.outcome().is_some_and(|end| end.winner.is_none()));
            assert!(game.step().outcome.is_some());
            let order = MatchCommand::Seat(dotaoss_proto::SeatOrder::Glyph);
            assert_eq!(
                game.submit(SlotId::of::<0>(), 1, None, order),
                Err(SubmitError::MatchOver)
            );
        }
        let mut game = all_pick_duel();
        assert!(game.spawn_from_draft(drafted(duel, None)));
        assert!(!game.is_cancelled());
        assert_eq!(game.drifts(), 0);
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
            disconnect_grace_ticks: None,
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
            disconnect_grace_ticks: None,
        };
        let mut m = Match::new(&setup, &MatchSecrets::from_seed(99)).expect("valid setup");

        // Tick 1: Radiant slot 0 buys an Iron Branch so tick 1 carries distinct orders & events.
        m.submit(
            SlotId::of::<0>(),
            1,
            Some(m.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Buy {
                    item: ItemId::IRON_BRANCH,
                },
                queue: dotaoss_proto::QueueMode::Now,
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
            SlotId::of::<0>(),
            2,
            Some(m.tick()),
            MatchCommand::Unit {
                unit: None,
                order: Order::Buy {
                    item: ItemId::HEALING_SALVE,
                },
                queue: dotaoss_proto::QueueMode::Now,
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
            disconnect_grace_ticks: None,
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
        use dotaoss_proto::{AbilitySlot, ItemId, OutgoingOrder, ReplayRecord, ServerMsg};

        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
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
            let mut rec = None;
            let mut cast = None;
            for msg in stream {
                match msg {
                    LocalMessage::Tick(r) => rec = Some(r.as_ref().clone()),
                    LocalMessage::Wire(w) => {
                        if let ServerMsg::WorkshopCastability(c) = w.as_ref() {
                            cast = Some(c.clone());
                        }
                    }
                }
            }
            let rec = rec.expect("tick record");
            (rec.view, rec.events, cast)
        };

        let check_tick = |machine: &mut Match,
                          local: &mut LocalMatch,
                          streams: &[Vec<LocalMessage>],
                          expected_orders: Option<&[SlotOrder]>| {
            let tick = machine.tick().index();
            assert_eq!(tick, local.tick(), "tick index diverged");
            assert_eq!(
                machine.hash().0,
                local.hash(),
                "world hash diverged at tick {tick}"
            );

            if let Some(local_slot_orders) = expected_orders {
                assert_eq!(
                    machine.last_taken_orders(),
                    local_slot_orders,
                    "taken orders diverged at tick {tick}"
                );
            }

            let mut match_tape = Vec::new();
            match_tape.push(ReplayRecord::Orders {
                tick: Tick::new(tick),
                orders: machine.last_taken_orders().to_vec(),
            });
            let (full_view, full_events, side_facts) = {
                let rec = machine.record();
                (rec.view.clone(), rec.events.clone(), rec.side_facts.clone())
            };
            if !side_facts.is_empty() {
                match_tape.push(ReplayRecord::SideFacts(side_facts));
            }
            match_tape.push(ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                dotaoss_proto::FullRecord {
                    tick: Tick::new(tick),
                    view: full_view,
                    events: full_events,
                },
            ))));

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
            let seen = machine.tick();
            if step_idx == 2 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Buy {
                        item: ItemId::IRON_BRANCH,
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
                seq[1] += 1;
                dire_orders.push(OutgoingOrder::unit(
                    seq[1],
                    None,
                    Order::Buy {
                        item: ItemId::FAERIE_FIRE,
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            } else if step_idx == 5 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Learn {
                        slot: AbilitySlot::of::<0>(),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
                seq[1] += 1;
                dire_orders.push(OutgoingOrder::unit(
                    seq[1],
                    None,
                    Order::Learn {
                        slot: AbilitySlot::of::<0>(),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            } else if step_idx == 10 || step_idx == machine.horn_tick() + 30 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(-200, -200)),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
                seq[1] += 1;
                dire_orders.push(OutgoingOrder::unit(
                    seq[1],
                    None,
                    Order::Attack {
                        target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(200, 200)),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            } else if step_idx == 20 {
                seq[0] += 1;
                rad_orders.push(OutgoingOrder::unit(
                    seq[0],
                    None,
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(-800, -800)),
                    },
                    seen,
                    dotaoss_proto::QueueMode::Now,
                ));
            }

            for (slot_idx, orders) in [(0u8, &rad_orders), (1u8, &dire_orders)] {
                let slot = SlotId::new(slot_idx).expect("slot fits");
                for o in orders {
                    machine
                        .submit(
                            slot,
                            o.seq,
                            Some(o.seen),
                            MatchCommand::from_recorded(o.order.clone()),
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

    fn sight_parity_grid(info: &MatchInfo, focus: &[Vec2]) -> Vec<Vec2> {
        let mut pts = Vec::with_capacity(16 * 16 + focus.len() + 2);
        pts.push(info.fountains[0]);
        pts.push(info.fountains[1]);
        pts.extend_from_slice(focus);
        // 16x16 dense grid spanning the playable DOTA_ID terrain (lanes, river, cliffs, trees, pits).
        for gx in 0..16i32 {
            for gy in 0..16i32 {
                let x = 1024 + gx * 1092;
                let y = 1024 + gy * 1092;
                pts.push(Vec2::from_ints(x, y));
            }
        }
        pts
    }

    fn assert_world_sight_matches_core_grid(
        m: &Match,
        rec: &SpectatorRecord,
        sight_map: &dotaoss_core::vision::SightMap,
        cache: &mut dotaoss_core::vision::SightCache,
        core_sight: &mut dotaoss_core::vision::Sight,
        extra: &[dotaoss_core::vision::ExtraSight],
        grid: &[Vec2],
    ) {
        use dotaoss_core::vision::{Sight as CoreSight, VisionFrame};
        let frame = VisionFrame::from_view(&rec.view).with_extra_sights(extra);
        CoreSight::compute_into(sight_map, rec.tick, &frame, cache, core_sight)
            .expect("compute core sight");
        let world_sight = m.sight();
        let bound = Fixed::from_int(24);
        for team in [Team::Radiant, Team::Dire] {
            for &pt in grid {
                assert_eq!(
                    world_sight.lit(team, pt),
                    core_sight.lit(team, pt),
                    "lit mismatch at tick {} for {team:?} at {pt:?}",
                    rec.tick.index()
                );
                assert_eq!(
                    world_sight.true_sight(team, pt, bound),
                    core_sight.true_sight(team, pt, bound),
                    "true_sight mismatch at tick {} for {team:?} at {pt:?}",
                    rec.tick.index()
                );
            }
        }
    }

    #[test]
    fn world_sight_matches_core_vision_sight_compute_into() {
        use dotaoss_core::match_info::MatchGeometry;
        use dotaoss_core::vision::{Sight as CoreSight, SightCache, SightMap};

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
            disconnect_grace_ticks: None,
        };
        let mut m = Match::new(&setup, &MatchSecrets::from_seed(31337)).expect("match");
        let geometry = MatchGeometry::new(m.info()).expect("geometry");
        let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
        let mut cache = SightCache::new();
        let mut core_sight = CoreSight::default();
        let grid = sight_parity_grid(
            m.info(),
            &[
                Vec2::from_ints(9216, 9216),
                Vec2::from_ints(7000, 7000),
                Vec2::from_ints(11500, 11500),
            ],
        );

        for step_idx in 0..=60u32 {
            if step_idx == 2 {
                for (slot, dest) in [
                    (SlotId::of::<0>(), Vec2::from_ints(9216, 9216)),
                    (SlotId::of::<5>(), Vec2::from_ints(9216, 9216)),
                ] {
                    m.submit(
                        slot,
                        1,
                        Some(m.tick()),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Move {
                                target: dotaoss_proto::NavTarget::Pos(dest),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    )
                    .expect("submit move");
                }
            }
            let rec = m.record().clone();
            let extra = m.extra_ordinary_sights_for_test();
            assert_world_sight_matches_core_grid(
                &m,
                &rec,
                &sight_map,
                &mut cache,
                &mut core_sight,
                &extra,
                &grid,
            );
            let _ = m.step();
        }
    }

    #[test]
    fn live_match_side_matches_side_projector_byte_for_byte() {
        use dotaoss_core::match_info::MatchGeometry;
        use dotaoss_core::projection::SideProjector;
        use dotaoss_core::vision::{Sight as CoreSight, SightCache, SightMap, VisionFrame};
        use dotaoss_proto::{
            AbilityId, AbilitySlot, EffectId, ItemId, ItemSlot, StatusFlags, Target, UnitKind,
        };

        let picks: Vec<Pick> = [
            HeroId::MONKEY_KING,    // Slot 0 (Radiant): Mischief
            HeroId::TERRORBLADE,    // Slot 1 (Radiant): Conjure Image + Manta illusions
            HeroId::LINA,           // Slot 2 (Radiant): Wards + Essence Distiller + Laguna/LSA
            HeroId::BOUNTY_HUNTER,  // Slot 3 (Radiant): Shadow Walk invisibility
            HeroId::AXE,            // Slot 4 (Radiant): frontline combat
            HeroId::PHANTOM_LANCER, // Slot 5 (Dire): Manta illusions
            HeroId::CRYSTAL_MAIDEN, // Slot 6 (Dire): Wards + Shadow Blade invisibility
            HeroId::LION,           // Slot 7 (Dire): Earth Spike + Finger of Death
            HeroId::VIPER,          // Slot 8 (Dire): Nethertoxin ground zone + frontline combat
            HeroId::ZEUS,           // Slot 9 (Dire): early kill target to charge Distiller
        ]
        .into_iter()
        .enumerate()
        .map(|(i, hero)| Pick {
            slot: SlotId::new(i as u8).expect("slot fits"),
            team: if i < 5 { Team::Radiant } else { Team::Dire },
            hero,
        })
        .collect();

        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 30,
            draft: DraftSetup::Fixed(picks),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: false,
            catalogue: Catalogue::FULL,
            sandbox: Some(Sandbox {
                cheats: true,
                ..Sandbox::default()
            }),
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let mut m = Match::new(&setup, &MatchSecrets::from_seed(9001)).expect("match");
        let info = m.info().clone();
        let key = m.projection_key();
        let geometry = MatchGeometry::new(&info).expect("geometry");
        let sight_map = SightMap::from_geometry(&geometry).expect("sight map");
        let mut cache_plain = SightCache::new();
        let mut core_sight_plain = CoreSight::default();
        let mut cache_grid = SightCache::new();
        let mut core_sight_grid = CoreSight::default();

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

        let mid = Vec2::from_ints(9216, 9216);
        let rad_obs_spot = Vec2::from_ints(9000, 9100);
        let rad_sen_spot = Vec2::from_ints(9080, 9140);
        let dire_obs_spot = Vec2::from_ints(9320, 9240);
        let dire_sen_spot = Vec2::from_ints(9260, 9190);
        let bottle_spot = Vec2::from_ints(9220, 9210);
        let grid = sight_parity_grid(
            &info,
            &[
                mid,
                rad_obs_spot,
                rad_sen_spot,
                dire_obs_spot,
                dire_sen_spot,
                bottle_spot,
                Vec2::from_ints(8750, 8800),
                Vec2::from_ints(9650, 9600),
            ],
        );

        let mut seqs = [0u32; 10];
        let mut submit = |m: &mut Match, slot: SlotId, cmd: MatchCommand| {
            let idx = slot.index() as usize;
            seqs[idx] += 1;
            m.submit(slot, seqs[idx], Some(m.tick()), cmd)
                .expect("submit combat command");
        };
        let find_ability = |view: &WorldView, slot: SlotId, id: AbilityId| -> AbilitySlot {
            let hero = view
                .units
                .iter()
                .find(|u| u.owner == Some(slot) && u.kind == UnitKind::Hero && !u.is_illusion)
                .expect("hero in view");
            let idx = hero
                .abilities
                .iter()
                .position(|a| a.id == id)
                .unwrap_or_else(|| panic!("ability {id:?} on {slot:?}"));
            AbilitySlot::new(idx as u8).expect("ability slot fits")
        };
        let find_item = |view: &WorldView, slot: SlotId, id: ItemId| -> ItemSlot {
            let hero = view
                .units
                .iter()
                .find(|u| u.owner == Some(slot) && u.kind == UnitKind::Hero && !u.is_illusion)
                .expect("hero in view");
            let idx = hero
                .items
                .iter()
                .position(|it| it.as_ref().is_some_and(|i| i.id == id))
                .unwrap_or_else(|| panic!("item {id:?} on {slot:?}"));
            ItemSlot::new(idx as u8).expect("item slot fits")
        };
        let hero_side_id = |view: &WorldView, slot: SlotId| -> Option<EntityId> {
            view.units
                .iter()
                .find(|u| u.owner == Some(slot) && u.kind == UnitKind::Hero && !u.is_illusion)
                .map(|u| u.id)
        };

        let mut saw_radiant_illusion = false;
        let mut saw_dire_illusion = false;
        let mut saw_mischief = false;
        let mut saw_observer_ward = false;
        let mut saw_sentry_ward = false;
        let mut saw_invisible_hero = false;
        let mut saw_distiller_ground_use = false;
        let mut saw_distiller_debuff = false;
        let mut saw_ground_zone = false;
        let mut saw_hero_damage = false;
        let mut saw_hero_death = false;

        for step_idx in 0..=150u32 {
            // Script a full 5v5 combat sequence exercising illusions, Mischief, Observer+Sentry
            // wards, invisibility, ground zones, hero death, and Essence Distiller ground vision.
            match step_idx {
                1 => {
                    submit(
                        &mut m,
                        SlotId::of::<0>(),
                        MatchCommand::Cheat {
                            unit: None,
                            cheat: Cheat::StartGame,
                        },
                    );
                    // Grant levels and items while heroes are still in their fountains so mid-tick
                    // `LevelUp` visibility matches end-of-tick visibility before teleporting.
                    for slot_idx in [0u8, 1, 2, 3, 4, 5, 6, 7, 8] {
                        submit(
                            &mut m,
                            SlotId::new(slot_idx).expect("slot fits"),
                            MatchCommand::Cheat {
                                unit: None,
                                cheat: Cheat::Levels { count: 12 },
                            },
                        );
                    }
                    for (slot, item) in [
                        (SlotId::of::<1>(), ItemId::MANTA),
                        (SlotId::of::<2>(), ItemId::ESSENCE_DISTILLER),
                        (SlotId::of::<2>(), ItemId::OBSERVER_WARD),
                        (SlotId::of::<2>(), ItemId::DAGON),
                        (SlotId::of::<4>(), ItemId::SENTRY_WARD),
                        (SlotId::of::<5>(), ItemId::MANTA),
                        (SlotId::of::<6>(), ItemId::OBSERVER_WARD),
                        (SlotId::of::<6>(), ItemId::SHADOW_BLADE),
                        (SlotId::of::<8>(), ItemId::SENTRY_WARD),
                    ] {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Cheat {
                                unit: None,
                                cheat: Cheat::Item { item },
                            },
                        );
                    }
                }
                2 => {
                    let spots = [
                        (SlotId::of::<0>(), Vec2::from_ints(8800, 8950)), // Monkey King
                        (SlotId::of::<1>(), Vec2::from_ints(8850, 9100)), // Terrorblade
                        (SlotId::of::<2>(), Vec2::from_ints(8950, 9000)), // Lina
                        (SlotId::of::<3>(), Vec2::from_ints(8900, 9200)), // Bounty Hunter
                        (SlotId::of::<4>(), Vec2::from_ints(9050, 9050)), // Axe
                        (SlotId::of::<5>(), Vec2::from_ints(9500, 9350)), // Phantom Lancer
                        (SlotId::of::<6>(), Vec2::from_ints(9450, 9200)), // Crystal Maiden
                        (SlotId::of::<7>(), Vec2::from_ints(9550, 9250)), // Lion
                        (SlotId::of::<8>(), Vec2::from_ints(9400, 9150)), // Sven
                        (SlotId::of::<9>(), Vec2::from_ints(9150, 9050)), // Zeus (level 1 burst target)
                    ];
                    for (slot, at) in spots {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Cheat {
                                unit: None,
                                cheat: Cheat::Teleport { at },
                            },
                        );
                    }
                }
                3 => {
                    let rec = m.record().clone();
                    let tb_conjure =
                        find_ability(&rec.view, SlotId::of::<1>(), AbilityId::CONJURE_IMAGE);
                    let lina_lsa =
                        find_ability(&rec.view, SlotId::of::<2>(), AbilityId::LIGHT_STRIKE_ARRAY);
                    let lina_laguna =
                        find_ability(&rec.view, SlotId::of::<2>(), AbilityId::LAGUNA_BLADE);
                    let bh_invis =
                        find_ability(&rec.view, SlotId::of::<3>(), AbilityId::SHADOW_WALK);
                    let lion_spike =
                        find_ability(&rec.view, SlotId::of::<7>(), AbilityId::EARTH_SPIKE);
                    let viper_toxin =
                        find_ability(&rec.view, SlotId::of::<8>(), AbilityId::NETHERTOXIN);
                    for (slot, ab) in [
                        (SlotId::of::<1>(), tb_conjure),
                        (SlotId::of::<2>(), lina_lsa),
                        (SlotId::of::<2>(), lina_laguna),
                        (SlotId::of::<3>(), bh_invis),
                        (SlotId::of::<7>(), lion_spike),
                        (SlotId::of::<8>(), viper_toxin),
                    ] {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Unit {
                                unit: None,
                                order: Order::Learn { slot: ab },
                                queue: dotaoss_proto::QueueMode::Now,
                            },
                        );
                    }
                }
                5 => {
                    // Lina casts Laguna Blade + Dagon on level-1 Zeus -> kills Zeus and grants
                    // Essence Distiller charges to Lina.
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let lina_laguna =
                        find_ability(&rad_view, SlotId::of::<2>(), AbilityId::LAGUNA_BLADE);
                    let lina_dagon = find_item(&rad_view, SlotId::of::<2>(), ItemId::DAGON);
                    let zeus_id = hero_side_id(&rad_view, SlotId::of::<9>()).expect("visible Zeus");
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: lina_laguna,
                                target: Target::Unit(zeus_id),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: lina_dagon,
                                target: Target::Unit(zeus_id),
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                }
                25 => {
                    // After Zeus dies (charging Essence Distiller): cast Mischief, Conjure Image,
                    // Manta on both sides, Shadow Walk, Shadow Blade, and plant Observer+Sentry wards.
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let dire_view = m.side(Side::Dire).view.clone();
                    let mk_mischief =
                        find_ability(&rad_view, SlotId::of::<0>(), AbilityId::MISCHIEF);
                    let tb_conjure =
                        find_ability(&rad_view, SlotId::of::<1>(), AbilityId::CONJURE_IMAGE);
                    let tb_manta = find_item(&rad_view, SlotId::of::<1>(), ItemId::MANTA);
                    let lina_obs = find_item(&rad_view, SlotId::of::<2>(), ItemId::OBSERVER_WARD);
                    let bh_invis =
                        find_ability(&rad_view, SlotId::of::<3>(), AbilityId::SHADOW_WALK);
                    let pl_manta = find_item(&dire_view, SlotId::of::<5>(), ItemId::MANTA);
                    let cm_obs = find_item(&dire_view, SlotId::of::<6>(), ItemId::OBSERVER_WARD);
                    submit(
                        &mut m,
                        SlotId::of::<0>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: mk_mischief,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<1>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: tb_conjure,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<1>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: tb_manta,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: lina_obs,
                                target: Target::Pos(rad_obs_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<3>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: bh_invis,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<5>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: pl_manta,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<6>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: cm_obs,
                                target: Target::Pos(dire_obs_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                }
                35 => {
                    // Plant Sentry Wards on both sides and activate Crystal Maiden's Shadow Blade.
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let dire_view = m.side(Side::Dire).view.clone();
                    let axe_sen = find_item(&rad_view, SlotId::of::<4>(), ItemId::SENTRY_WARD);
                    let sven_sen = find_item(&dire_view, SlotId::of::<8>(), ItemId::SENTRY_WARD);
                    let cm_sb = find_item(&dire_view, SlotId::of::<6>(), ItemId::SHADOW_BLADE);
                    submit(
                        &mut m,
                        SlotId::of::<4>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: axe_sen,
                                target: Target::Pos(rad_sen_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<8>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: sven_sen,
                                target: Target::Pos(dire_sen_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<6>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: cm_sb,
                                target: Target::None,
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                }
                45 => {
                    // Drop Essence Distiller bottle at `bottle_spot` (within Lina's cast range)
                    // and start mid-river combat engagement (LSA ground zone + Earth Spike + attacks).
                    let rad_view = m.side(Side::Radiant).view.clone();
                    let dire_view = m.side(Side::Dire).view.clone();
                    let lina_distiller =
                        find_item(&rad_view, SlotId::of::<2>(), ItemId::ESSENCE_DISTILLER);
                    let lina_lsa =
                        find_ability(&rad_view, SlotId::of::<2>(), AbilityId::LIGHT_STRIKE_ARRAY);
                    let lion_spike =
                        find_ability(&dire_view, SlotId::of::<7>(), AbilityId::EARTH_SPIKE);
                    let viper_toxin =
                        find_ability(&dire_view, SlotId::of::<8>(), AbilityId::NETHERTOXIN);
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Use {
                                slot: lina_distiller,
                                target: Target::Pos(bottle_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<2>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: lina_lsa,
                                target: Target::Pos(Vec2::from_ints(9400, 9150)),
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<7>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: lion_spike,
                                target: Target::Pos(Vec2::from_ints(9050, 9050)),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    submit(
                        &mut m,
                        SlotId::of::<8>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Cast {
                                slot: viper_toxin,
                                target: Target::Pos(bottle_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Now,
                        },
                    );
                    // Send frontliners and heroes into active combat across the ward/bottle area.
                    submit(
                        &mut m,
                        SlotId::of::<8>(),
                        MatchCommand::Unit {
                            unit: None,
                            order: Order::Attack {
                                target: dotaoss_proto::AttackTarget::Pos(bottle_spot),
                            },
                            queue: dotaoss_proto::QueueMode::Append,
                        },
                    );
                    for (slot, dest) in [
                        (SlotId::of::<4>(), Vec2::from_ints(9400, 9150)),
                        (SlotId::of::<3>(), dire_sen_spot),
                    ] {
                        submit(
                            &mut m,
                            slot,
                            MatchCommand::Unit {
                                unit: None,
                                order: Order::Attack {
                                    target: dotaoss_proto::AttackTarget::Pos(dest),
                                },
                                queue: dotaoss_proto::QueueMode::Now,
                            },
                        );
                    }
                }
                _ => {}
            }

            let rec = m.record().clone();
            // Record non-vacuous witnesses of all tested 5v5 combat mechanics.
            for u in &rec.view.units {
                if u.is_illusion {
                    if u.team == Team::Radiant {
                        saw_radiant_illusion = true;
                    } else if u.team == Team::Dire {
                        saw_dire_illusion = true;
                    }
                }
                if u.kind == UnitKind::Hero
                    && u.effects
                        .iter()
                        .any(|e| e.id == EffectId::MISCHIEF_TRANSFORM)
                {
                    saw_mischief = true;
                }
                if u.kind == UnitKind::Hero && (u.statuses.bits & StatusFlags::INVISIBLE) != 0 {
                    saw_invisible_hero = true;
                }
                if u.kind == UnitKind::Ward && u.vision_radius().is_some_and(|r| r.raw > 0) {
                    saw_observer_ward = true;
                }
                if u.kind == UnitKind::WardSentry
                    && u.true_sight_radius().is_some_and(|r| r.raw > 0)
                {
                    saw_sentry_ward = true;
                }
                if u.effects
                    .iter()
                    .any(|e| e.id == EffectId::ESSENCE_DISTILLER_DAMAGE)
                {
                    saw_distiller_debuff = true;
                }
            }
            if !rec.view.ground_zones.is_empty() {
                saw_ground_zone = true;
            }
            for ev in &rec.events {
                match ev {
                    EventKind::ItemUsed {
                        item: ItemId::ESSENCE_DISTILLER,
                        at: Some(_),
                        target: None,
                        ..
                    } => saw_distiller_ground_use = true,
                    EventKind::Damaged { .. } => saw_hero_damage = true,
                    EventKind::Died { .. } => saw_hero_death = true,
                    _ => {}
                }
            }

            // Per-tick dense-grid Sight parity check: World::sight() vs CoreSight::compute_into.
            let world_extra = m.extra_ordinary_sights_for_test();
            assert_world_sight_matches_core_grid(
                &m,
                &rec,
                &sight_map,
                &mut cache_grid,
                &mut core_sight_grid,
                &world_extra,
                &grid,
            );

            // Plain precomputed sight intentionally omits `extra_sights` to prove
            // `SideProjector::project_into(.., Some(sight), ..)` still honors Essence Distiller.
            CoreSight::compute_into(
                &sight_map,
                rec.tick,
                &VisionFrame::from_view(&rec.view),
                &mut cache_plain,
                &mut core_sight_plain,
            )
            .expect("core sight");

            for side in Side::ALL {
                let idx = side.index();
                let live = Arc::clone(m.side(side));
                proj_none[idx]
                    .project_into(&rec, None, &mut out_none[idx])
                    .expect("project none");
                proj_some[idx]
                    .project_into(&rec, Some(&core_sight_plain), &mut out_some[idx])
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

        assert!(
            saw_radiant_illusion,
            "expected Radiant illusions in 5v5 window"
        );
        assert!(saw_dire_illusion, "expected Dire illusions in 5v5 window");
        assert!(
            saw_mischief,
            "expected Monkey King Mischief disguise in 5v5 window"
        );
        assert!(saw_observer_ward, "expected Observer Ward in 5v5 window");
        assert!(saw_sentry_ward, "expected Sentry Ward in 5v5 window");
        assert!(saw_invisible_hero, "expected invisible hero in 5v5 window");
        assert!(
            saw_distiller_ground_use,
            "expected Essence Distiller ground bottle drop in 5v5 window"
        );
        assert!(
            saw_distiller_debuff,
            "expected Essence Distiller ground bottle latch debuff in 5v5 window"
        );
        assert!(saw_ground_zone, "expected ground zone in 5v5 window");
        assert!(saw_hero_damage, "expected hero combat damage in 5v5 window");
        assert!(saw_hero_death, "expected hero death in 5v5 window");
    }
}
