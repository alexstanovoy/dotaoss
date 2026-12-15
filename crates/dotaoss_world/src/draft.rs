//! Deterministic host-tick draft state machines (All Pick, Captains Mode, Ability Draft)
//! and pre-match lobby clock (Dota 7.42a / build 7029).
//!
//! Zero wall-clock dependencies: every selection window, penalty tick, reserve pool,
//! turn timeout, and strategy countdown advances strictly on 30 Hz host ticks using an
//! RNG stream derived independently from gameplay randomness.

use core::fmt;

use dotaoss_core::{
    CaptainsModeConfig, CaptainsModeDraft, CaptainsModeError, HEROES, hero_def, rules,
};
use dotaoss_proto::{
    AbilityDraftPool, AbilityDraftSnapshot, CaptainsModeState, DraftChoice, DraftedKit, HeroId,
    MAX_SEATS, Pick, PickPhase, SlotId, Team,
};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::Rng as _;

use crate::engine::Fnv;
use crate::game::{
    AbilityDraftConfig, AbilityDraftError, AbilityDraftSession, DEFAULT_AD_EXTRA_HEROES,
    DEFAULT_AD_PICK_TIMEOUT_TICKS, DraftError as AbilityDraftPickError, MatchRng, MatchSecrets,
};

/// Host simulation tick rate (30 Hz).
pub const TICKS_PER_SECOND: u32 = rules::TICKS_PER_SECOND;
/// Dota 7.42a All Pick selection duration in host ticks (75 s = 2,250 ticks).
pub const ALL_PICK_SELECT_TICKS: u32 = rules::PICK_SECS as u32 * TICKS_PER_SECOND;
/// Dota 7.42a All Pick late-pick penalty duration in host ticks (30 s = 900 ticks).
pub const ALL_PICK_PENALTY_TICKS: u32 = rules::PICK_PENALTY_SECS as u32 * TICKS_PER_SECOND;
/// Dota 7.42a strategy / tactical time in host ticks (30 s = 900 ticks).
pub const STRATEGY_TICKS: u32 = rules::TACTICAL_SECS as u32 * TICKS_PER_SECOND;
/// Dota 7.42a Ability Draft per-turn timeout in host ticks (7 s = 210 ticks).
pub const AD_PICK_TIMEOUT_TICKS: u32 = DEFAULT_AD_PICK_TIMEOUT_TICKS;
/// Dota 7.42a Ability Draft extra hero bodies in pool (`2`).
pub const AD_EXTRA_HEROES: u8 = DEFAULT_AD_EXTRA_HEROES;

/// Converts a duration in milliseconds to 30 Hz host ticks, rounding any positive duration up.
#[inline]
pub const fn ms_to_ticks_ceil(ms: u64) -> u32 {
    if ms == 0 {
        return 0;
    }
    let ticks = ms.saturating_mul(TICKS_PER_SECOND as u64).div_ceil(1_000);
    if ticks > u32::MAX as u64 {
        u32::MAX
    } else {
        ticks as u32
    }
}

/// Converts a 30 Hz host tick count to whole milliseconds (exact for multiples of 3 ticks = 100 ms).
#[inline]
pub const fn ticks_to_ms(ticks: u64) -> u32 {
    let ms = ticks.saturating_mul(1_000) / (TICKS_PER_SECOND as u64);
    if ms > u32::MAX as u64 {
        u32::MAX
    } else {
        ms as u32
    }
}

/// Milliseconds elapsed during host tick `tick_index` at 30 Hz using exact rational pacing
/// (`33, 33, 34, ...` ms so every 30 host ticks sum to exactly 1,000 ms with zero cumulative drift).
#[inline]
pub const fn cm_tick_ms(tick_index: u64) -> u32 {
    let before = tick_index.saturating_mul(1_000) / (TICKS_PER_SECOND as u64);
    let after = tick_index.saturating_add(1).saturating_mul(1_000) / (TICKS_PER_SECOND as u64);
    (after - before) as u32
}

/// Pure host-tick lobby selection clock used by network hosts before `Match` starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyClock {
    /// Not every seat has been held yet; selection has not started.
    Waiting,
    /// Seats pick freely until `ends_tick`.
    Selecting { ends_tick: u64 },
    /// Captains Mode draft and hero assignment (driven on 30 Hz host ticks).
    CaptainsMode,
    /// Selection ran out at `since_tick`; unpicked seats lose starting gold until `ends_tick`.
    Late { since_tick: u64, ends_tick: u64 },
    /// Every pick is final; the match starts at `ends_tick`.
    Tactical { ends_tick: u64 },
}

impl LobbyClock {
    /// Starts selection at `now_tick` for `select_ticks` host ticks.
    #[inline]
    pub const fn start(now_tick: u64, select_ticks: u32) -> Self {
        Self::Selecting {
            ends_tick: now_tick.saturating_add(select_ticks as u64),
        }
    }

    /// Transitions from selection expiry at `ends_tick` into the late-pick penalty window.
    #[inline]
    pub const fn run_out(ends_tick: u64, penalty_ticks: u32) -> Self {
        Self::Late {
            since_tick: ends_tick,
            ends_tick: ends_tick.saturating_add(penalty_ticks as u64),
        }
    }

    /// Transitions into the strategy / tactical phase at `now_tick`.
    #[inline]
    pub const fn tactical(now_tick: u64, tactical_ticks: u32) -> Self {
        Self::Tactical {
            ends_tick: now_tick.saturating_add(tactical_ticks as u64),
        }
    }

    /// Host tick at which the clock next transitions on its own.
    #[inline]
    pub const fn due_tick(&self) -> Option<u64> {
        match *self {
            Self::Selecting { ends_tick }
            | Self::Late { ends_tick, .. }
            | Self::Tactical { ends_tick } => Some(ends_tick),
            Self::Waiting | Self::CaptainsMode => None,
        }
    }

    /// Whole seconds elapsed in the late-pick penalty window at `now_tick`, capped at its end.
    #[inline]
    pub const fn late_secs(&self, now_tick: u64) -> u32 {
        match *self {
            Self::Late {
                since_tick,
                ends_tick,
            } => {
                let capped = if now_tick < ends_tick {
                    now_tick
                } else {
                    ends_tick
                };
                (capped.saturating_sub(since_tick) / (TICKS_PER_SECOND as u64)) as u32
            }
            _ => 0,
        }
    }

    /// Whether picks become immediately locked as soon as they are made.
    #[inline]
    pub const fn is_past_selection(&self) -> bool {
        !matches!(
            self,
            Self::Waiting | Self::Selecting { .. } | Self::CaptainsMode
        )
    }

    /// Wire [`PickPhase`] projection at `now_tick`.
    #[inline]
    pub const fn phase(&self, now_tick: u64) -> PickPhase {
        match *self {
            Self::Waiting | Self::CaptainsMode => PickPhase::Waiting,
            Self::Selecting { ends_tick } => PickPhase::Selecting {
                left_ms: ticks_to_ms(ends_tick.saturating_sub(now_tick)),
            },
            Self::Late { ends_tick, .. } => PickPhase::Late {
                left_ms: ticks_to_ms(ends_tick.saturating_sub(now_tick)),
            },
            Self::Tactical { ends_tick } => PickPhase::Tactical {
                left_ms: ticks_to_ms(ends_tick.saturating_sub(now_tick)),
            },
        }
    }
}

/// One seat participating in a tick-driven draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DraftSeat {
    pub slot: SlotId,
    pub team: Team,
    pub bot: bool,
    pub dummy: bool,
}

impl DraftSeat {
    /// Human player seat.
    #[inline]
    pub const fn player(slot: SlotId, team: Team) -> Self {
        Self {
            slot,
            team,
            bot: false,
            dummy: false,
        }
    }

    /// Bot seat (bot-only lobbies skip the strategy countdown).
    #[inline]
    pub const fn bot(slot: SlotId, team: Team) -> Self {
        Self {
            slot,
            team,
            bot: true,
            dummy: false,
        }
    }

    /// Unconnected dummy seat (never triggers disconnect pause lock or disconnect abandon).
    #[inline]
    pub const fn dummy(slot: SlotId, team: Team) -> Self {
        Self {
            slot,
            team,
            bot: false,
            dummy: true,
        }
    }
}

/// Configuration for a tick-driven All Pick draft inside [`crate::Match`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllPickTimings {
    pub seats: Vec<DraftSeat>,
    pub allowed_heroes: Option<Vec<HeroId>>,
    pub same_heroes: bool,
    pub select_ticks: u32,
    pub penalty_ticks: u32,
    pub strategy_ticks: u32,
}

impl AllPickTimings {
    /// Standard Dota 7.42a All Pick timings (75 s select, 30 s late penalty, 30 s strategy).
    pub fn standard(seats: Vec<DraftSeat>) -> Self {
        Self {
            seats,
            allowed_heroes: None,
            same_heroes: false,
            select_ticks: ALL_PICK_SELECT_TICKS,
            penalty_ticks: ALL_PICK_PENALTY_TICKS,
            strategy_ticks: STRATEGY_TICKS,
        }
    }
}

/// Configuration for a tick-driven Captains Mode draft inside [`crate::Match`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmTimings {
    pub seats: Vec<DraftSeat>,
    pub allowed_heroes: Option<Vec<HeroId>>,
    /// Explicit Captains Mode timers/first-pick override; `None` uses standard 7.42a timers
    /// with `first_pick` drawn deterministically from [`MatchSecrets`].
    pub config: Option<CaptainsModeConfig>,
    pub strategy_ticks: u32,
}

impl CmTimings {
    /// Standard Dota 7.42a Captains Mode timings (`10s / 20s / 30s / 130s reserve / 60s assign / 30s strategy`).
    pub fn standard(seats: Vec<DraftSeat>) -> Self {
        Self {
            seats,
            allowed_heroes: None,
            config: None,
            strategy_ticks: STRATEGY_TICKS,
        }
    }
}

/// Configuration for a tick-driven Ability Draft inside [`crate::Match`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdTimings {
    pub seats: Vec<DraftSeat>,
    pub config: AbilityDraftConfig,
    pub strategy_ticks: u32,
}

impl AdTimings {
    /// Standard Dota 7.42a Ability Draft timings (`7s` turn timeout, `2` extra pool heroes, `30s` strategy).
    pub fn standard(seats: Vec<DraftSeat>) -> Self {
        let seat_count = u8::try_from(seats.len()).unwrap_or(u8::MAX);
        Self {
            seats,
            config: AbilityDraftConfig {
                seat_count,
                ..AbilityDraftConfig::default()
            },
            strategy_ticks: STRATEGY_TICKS,
        }
    }
}

/// Draft-phase command submitted by a seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftAction {
    /// Select a hero during All Pick, or assign a drafted team hero during Captains Mode `HeroAssign`.
    PickHero(HeroId),
    /// Toggle lock-in / ready during All Pick (requires a picked hero).
    SetReady(bool),
    /// Claim `SlotId` as team captain during Captains Mode `CaptainPick`.
    SetCaptain(SlotId),
    /// Ban a hero during Captains Mode.
    Ban(HeroId),
    /// Draft a hero into the team's pool during Captains Mode.
    Draft(HeroId),
    /// Pick a hero body or ability during Ability Draft.
    TakeAbility(DraftChoice),
}

/// Match-control command submitted by a seat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchAction {
    /// Request a normal player pause (subject to 3:00 early ban and 5-minute cooldown).
    Pause,
    /// Request unpausing an active pause (subject to 1s min hold and 5s/30s enemy lock).
    Unpause,
    /// Request a debug pause (bypasses early ban and per-seat cooldown).
    DebugPause,
    /// Permanently leave the match (cancels during draft/strategy; abandons & checks forfeit in-match).
    Leave,
}

/// Current draft sub-phase exposed via [`crate::Phase::Draft`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftPhase {
    AllPick {
        selecting: bool,
        ticks_left: u32,
        late_ticks: u32,
    },
    CaptainsMode(CaptainsModeState),
    AbilityDraft(AbilityDraftSnapshot),
}

/// Why a draft setup could not be constructed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftSetupError {
    EmptySeats,
    TooManySeats { count: usize },
    DuplicateSeat(SlotId),
    InvalidTeam { slot: SlotId, team: Team },
    UnknownHero(HeroId),
    PoolTooSmall { available: usize, required: usize },
    CaptainsMode(CaptainsModeError),
    AbilityDraft(AbilityDraftError),
}

impl fmt::Display for DraftSetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySeats => f.write_str("draft requires at least one seat"),
            Self::TooManySeats { count } => {
                write!(f, "draft supports at most {MAX_SEATS} seats, got {count}")
            }
            Self::DuplicateSeat(slot) => write!(f, "duplicate draft seat slot {}", slot.0),
            Self::InvalidTeam { slot, team } => {
                write!(f, "draft seat {} has invalid team {team:?}", slot.0)
            }
            Self::UnknownHero(hero) => write!(f, "unknown hero {} in draft pool", hero.0),
            Self::PoolTooSmall {
                available,
                required,
            } => write!(
                f,
                "draft hero pool has {available} heroes, need at least {required}"
            ),
            Self::CaptainsMode(err) => fmt::Display::fmt(err, f),
            Self::AbilityDraft(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl std::error::Error for DraftSetupError {}

/// Why a [`DraftAction`] was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftSubmitError {
    NotInDraft,
    WrongMode,
    HeroNotAllowed(HeroId),
    HeroTaken(HeroId),
    PickLocked,
    NoHeroPicked,
    NotApplicable,
    AbilityDraft(AbilityDraftPickError),
}

impl fmt::Display for DraftSubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInDraft => f.write_str("match is not in draft phase"),
            Self::WrongMode => f.write_str("draft action does not apply to this draft mode"),
            Self::HeroNotAllowed(hero) => write!(f, "hero {} is not allowed in this draft", hero.0),
            Self::HeroTaken(hero) => write!(f, "hero {} is already taken", hero.0),
            Self::PickLocked => f.write_str("seat pick is already locked"),
            Self::NoHeroPicked => f.write_str("seat must pick a hero before readying"),
            Self::NotApplicable => f.write_str("draft action is not valid in the current stage"),
            Self::AbilityDraft(err) => fmt::Display::fmt(err, f),
        }
    }
}

impl std::error::Error for DraftSubmitError {}

#[derive(Clone, Debug)]
pub(crate) struct DraftComplete {
    pub picks: Vec<Pick>,
    pub kits: Option<Vec<DraftedKit>>,
    pub gold_lost: Vec<(SlotId, i32)>,
}

#[derive(Clone, Copy, Debug)]
struct AllPickSeat {
    seat: DraftSeat,
    hero: Option<HeroId>,
    locked: bool,
    ready: bool,
    late_secs: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AllPickStage {
    Selecting { ticks_left: u32 },
    Late { elapsed_ticks: u32, ticks_left: u32 },
}

#[derive(Clone, Debug)]
struct AllPickState {
    seats: Vec<AllPickSeat>,
    allowed: Vec<HeroId>,
    same_heroes: bool,
    penalty_ticks: u32,
    stage: AllPickStage,
}

#[derive(Clone, Debug)]
struct CmState {
    draft: CaptainsModeDraft,
    cm_ticks: u64,
}

#[derive(Clone, Debug)]
struct AdState {
    session: AbilityDraftSession,
    rng: MatchRng,
}

#[derive(Clone, Debug)]
enum ModeState {
    AllPick(AllPickState),
    CaptainsMode(Box<CmState>),
    AbilityDraft(Box<AdState>),
}

#[derive(Clone, Debug)]
enum Stage {
    Drafting(ModeState),
    Strategy {
        ticks_left: u32,
        result: DraftComplete,
    },
    PendingStart(DraftComplete),
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveDraft {
    seats: Vec<DraftSeat>,
    strategy_ticks: u32,
    hero_rng: ChaCha8Rng,
    stage: Stage,
}

fn validate_seats(seats: &[DraftSeat]) -> Result<(), DraftSetupError> {
    if seats.is_empty() {
        return Err(DraftSetupError::EmptySeats);
    }
    if seats.len() > MAX_SEATS {
        return Err(DraftSetupError::TooManySeats { count: seats.len() });
    }
    for (i, seat) in seats.iter().enumerate() {
        if !matches!(seat.team, Team::Radiant | Team::Dire) {
            return Err(DraftSetupError::InvalidTeam {
                slot: seat.slot,
                team: seat.team,
            });
        }
        if seats[..i].iter().any(|other| other.slot == seat.slot) {
            return Err(DraftSetupError::DuplicateSeat(seat.slot));
        }
    }
    Ok(())
}

fn resolve_hero_pool(
    allowed: Option<&[HeroId]>,
    min_required: usize,
) -> Result<Vec<HeroId>, DraftSetupError> {
    let pool = match allowed {
        None => (0..HEROES.len() as u16).map(HeroId).collect(),
        Some(list) => {
            let mut unique = Vec::with_capacity(list.len());
            for &hero in list {
                if hero_def(hero).is_none() {
                    return Err(DraftSetupError::UnknownHero(hero));
                }
                if !unique.contains(&hero) {
                    unique.push(hero);
                }
            }
            unique
        }
    };
    if pool.len() < min_required {
        return Err(DraftSetupError::PoolTooSmall {
            available: pool.len(),
            required: min_required,
        });
    }
    Ok(pool)
}

impl ActiveDraft {
    pub(crate) fn new_all_pick(
        timings: &AllPickTimings,
        secrets: &MatchSecrets,
    ) -> Result<Self, DraftSetupError> {
        validate_seats(&timings.seats)?;
        let min_heroes = if timings.same_heroes {
            1
        } else {
            timings.seats.len()
        };
        let allowed = resolve_hero_pool(timings.allowed_heroes.as_deref(), min_heroes)?;
        let hero_rng = secrets.hero_stream();
        let seats: Vec<AllPickSeat> = timings
            .seats
            .iter()
            .copied()
            .map(|seat| AllPickSeat {
                seat,
                hero: None,
                locked: false,
                ready: false,
                late_secs: 0,
            })
            .collect();
        let mut ap = AllPickState {
            seats,
            allowed,
            same_heroes: timings.same_heroes,
            penalty_ticks: timings.penalty_ticks,
            stage: AllPickStage::Selecting {
                ticks_left: timings.select_ticks,
            },
        };
        let mut active = Self {
            seats: timings.seats.clone(),
            strategy_ticks: timings.strategy_ticks,
            hero_rng,
            stage: Stage::Drafting(ModeState::AllPick(ap.clone())),
        };
        if timings.select_ticks == 0 {
            if timings.penalty_ticks > 0 {
                ap.stage = AllPickStage::Late {
                    elapsed_ticks: 0,
                    ticks_left: timings.penalty_ticks,
                };
                active.stage = Stage::Drafting(ModeState::AllPick(ap));
            } else {
                ap.draw_missing_picks(&mut active.hero_rng, 0);
                let result = ap.finish();
                active.enter_post_draft(result);
            }
        }
        Ok(active)
    }

    pub(crate) fn new_captains_mode(
        timings: &CmTimings,
        secrets: &MatchSecrets,
    ) -> Result<Self, DraftSetupError> {
        validate_seats(&timings.seats)?;
        let allowed = resolve_hero_pool(
            timings.allowed_heroes.as_deref(),
            dotaoss_core::CM_DRAFT_STEPS,
        )?;
        let mut hero_rng = secrets.hero_stream();
        let cm_seed = hero_rng.next_u64();
        let cfg = timings
            .config
            .unwrap_or_else(|| CaptainsModeConfig::from_seed(cm_seed));
        let radiant: Vec<SlotId> = timings
            .seats
            .iter()
            .filter(|s| s.team == Team::Radiant)
            .map(|s| s.slot)
            .collect();
        let dire: Vec<SlotId> = timings
            .seats
            .iter()
            .filter(|s| s.team == Team::Dire)
            .map(|s| s.slot)
            .collect();
        let draft = CaptainsModeDraft::new(cfg, cm_seed, allowed, &radiant, &dire)
            .map_err(DraftSetupError::CaptainsMode)?;
        Ok(Self {
            seats: timings.seats.clone(),
            strategy_ticks: timings.strategy_ticks,
            hero_rng,
            stage: Stage::Drafting(ModeState::CaptainsMode(Box::new(CmState {
                draft,
                cm_ticks: 0,
            }))),
        })
    }

    pub(crate) fn new_ability_draft(
        timings: &AdTimings,
        secrets: &MatchSecrets,
    ) -> Result<Self, DraftSetupError> {
        validate_seats(&timings.seats)?;
        let mut ad_rng = secrets.draft_rng();
        let seat_pairs: Vec<(SlotId, Team)> =
            timings.seats.iter().map(|s| (s.slot, s.team)).collect();
        let session = AbilityDraftSession::new(&mut ad_rng, &seat_pairs, timings.config)
            .map_err(DraftSetupError::AbilityDraft)?;
        Ok(Self {
            seats: timings.seats.clone(),
            strategy_ticks: timings.strategy_ticks,
            hero_rng: secrets.hero_stream(),
            stage: Stage::Drafting(ModeState::AbilityDraft(Box::new(AdState {
                session,
                rng: ad_rng,
            }))),
        })
    }

    pub(crate) fn seats(&self) -> &[DraftSeat] {
        &self.seats
    }

    pub(crate) fn only_bots(&self) -> bool {
        !self.seats.is_empty() && self.seats.iter().all(|s| s.bot || s.dummy)
    }

    pub(crate) fn draft_phase(&self) -> Option<DraftPhase> {
        let Stage::Drafting(mode) = &self.stage else {
            return None;
        };
        match mode {
            ModeState::AllPick(ap) => Some(match ap.stage {
                AllPickStage::Selecting { ticks_left } => DraftPhase::AllPick {
                    selecting: true,
                    ticks_left,
                    late_ticks: 0,
                },
                AllPickStage::Late {
                    elapsed_ticks,
                    ticks_left,
                } => DraftPhase::AllPick {
                    selecting: false,
                    ticks_left,
                    late_ticks: elapsed_ticks,
                },
            }),
            ModeState::CaptainsMode(cm) => cm.draft.state().map(DraftPhase::CaptainsMode),
            ModeState::AbilityDraft(ad) => Some(DraftPhase::AbilityDraft(ad.session.snapshot())),
        }
    }

    pub(crate) fn strategy_ticks_left(&self) -> u32 {
        match &self.stage {
            Stage::Strategy { ticks_left, .. } => *ticks_left,
            _ => 0,
        }
    }

    pub(crate) fn seat_hero(&self, slot: SlotId) -> Option<(Team, HeroId)> {
        match &self.stage {
            Stage::Drafting(ModeState::AllPick(ap)) => ap
                .seats
                .iter()
                .find(|s| s.seat.slot == slot)
                .and_then(|s| s.hero.map(|hero| (s.seat.team, hero))),
            Stage::Drafting(ModeState::CaptainsMode(cm)) => {
                let team = cm.draft.team_of(slot)?;
                let hero = cm.draft.assigned_hero(slot)?;
                Some((team, hero))
            }
            Stage::Drafting(ModeState::AbilityDraft(ad)) => ad
                .session
                .snapshot()
                .seats
                .into_iter()
                .find(|s| s.slot == slot)
                .and_then(|s| s.hero.map(|hero| (s.team, hero))),
            Stage::Strategy { result, .. } | Stage::PendingStart(result) => result
                .picks
                .iter()
                .find(|pick| pick.slot == slot)
                .map(|pick| (pick.team, pick.hero)),
        }
    }

    pub(crate) fn ability_draft_pool(&self) -> Option<&AbilityDraftPool> {
        match &self.stage {
            Stage::Drafting(ModeState::AbilityDraft(ad)) => Some(ad.session.pool()),
            _ => None,
        }
    }

    pub(crate) fn submit(
        &mut self,
        slot: SlotId,
        action: DraftAction,
    ) -> Result<(), DraftSubmitError> {
        let Stage::Drafting(mode) = &mut self.stage else {
            return Err(DraftSubmitError::NotInDraft);
        };
        let completed = match mode {
            ModeState::AllPick(ap) => ap.submit(slot, action)?,
            ModeState::CaptainsMode(cm) => cm.submit(slot, action)?,
            ModeState::AbilityDraft(ad) => match action {
                DraftAction::TakeAbility(choice) => {
                    ad.session
                        .submit_pick(slot, choice)
                        .map_err(DraftSubmitError::AbilityDraft)?;
                    if ad.session.is_complete() {
                        let (picks, kits) = ad
                            .session
                            .finish()
                            .map_err(DraftSubmitError::AbilityDraft)?;
                        Some(DraftComplete {
                            picks,
                            kits: Some(kits),
                            gold_lost: Vec::new(),
                        })
                    } else {
                        None
                    }
                }
                _ => return Err(DraftSubmitError::WrongMode),
            },
        };
        if let Some(result) = completed {
            self.enter_post_draft(result);
        }
        Ok(())
    }

    /// Advances the draft or strategy countdown by one 30 Hz host tick.
    /// Returns `Some(DraftComplete)` on the tick the world should be spawned at tick 0.
    pub(crate) fn step(&mut self) -> Option<DraftComplete> {
        let finished = match &mut self.stage {
            Stage::PendingStart(_) => {
                let Stage::PendingStart(result) = core::mem::replace(
                    &mut self.stage,
                    Stage::PendingStart(DraftComplete::empty()),
                ) else {
                    unreachable!("checked PendingStart");
                };
                return Some(result);
            }
            Stage::Strategy { ticks_left, .. } => {
                if *ticks_left > 1 {
                    *ticks_left -= 1;
                    return None;
                }
                let Stage::Strategy { result, .. } = core::mem::replace(
                    &mut self.stage,
                    Stage::PendingStart(DraftComplete::empty()),
                ) else {
                    unreachable!("checked Strategy");
                };
                return Some(result);
            }
            Stage::Drafting(mode) => match mode {
                ModeState::AllPick(ap) => ap.step(&mut self.hero_rng),
                ModeState::CaptainsMode(cm) => cm.step(),
                ModeState::AbilityDraft(ad) => {
                    let _ = ad.session.tick(&mut ad.rng);
                    if ad.session.is_complete() {
                        ad.session.finish().ok().map(|(picks, kits)| DraftComplete {
                            picks,
                            kits: Some(kits),
                            gold_lost: Vec::new(),
                        })
                    } else {
                        None
                    }
                }
            },
        };
        if let Some(result) = finished {
            if self.strategy_ticks == 0 || self.only_bots() {
                return Some(result);
            }
            self.stage = Stage::Strategy {
                ticks_left: self.strategy_ticks,
                result,
            };
        }
        None
    }

    pub(crate) fn hash(&self) -> u64 {
        let mut h = Fnv::new();
        h.u32(self.strategy_ticks);
        for seat in &self.seats {
            h.u32(u32::from(seat.slot.0));
            h.u32(u32::from(seat.team == Team::Dire));
        }
        match &self.stage {
            Stage::Drafting(ModeState::AllPick(ap)) => {
                h.u32(1);
                match ap.stage {
                    AllPickStage::Selecting { ticks_left } => {
                        h.u32(0);
                        h.u32(ticks_left);
                    }
                    AllPickStage::Late {
                        elapsed_ticks,
                        ticks_left,
                    } => {
                        h.u32(1);
                        h.u32(elapsed_ticks);
                        h.u32(ticks_left);
                    }
                }
                for seat in &ap.seats {
                    h.u32(seat.hero.map_or(u32::MAX, |id| u32::from(id.0)));
                    h.u32(u32::from(seat.locked) | (u32::from(seat.ready) << 1));
                    h.u32(seat.late_secs);
                }
            }
            Stage::Drafting(ModeState::CaptainsMode(cm)) => {
                h.u32(2);
                h.u64(cm.cm_ticks);
                if let Some(state) = cm.draft.state() {
                    h.u32(state.phase_left_ms);
                    h.u32(state.radiant_reserve_ms);
                    h.u32(state.dire_reserve_ms);
                    h.u32(state.bans.len() as u32);
                    for hero in &state.bans {
                        h.u32(u32::from(hero.0));
                    }
                    for hero in &state.radiant_picks {
                        h.u32(u32::from(hero.0));
                    }
                    for hero in &state.dire_picks {
                        h.u32(u32::from(hero.0));
                    }
                }
            }
            Stage::Drafting(ModeState::AbilityDraft(ad)) => {
                h.u32(3);
                h.u32(u32::from(ad.session.current_turn()));
                h.u32(ad.session.ticks_remaining());
                for seat in &ad.session.snapshot().seats {
                    h.u32(seat.hero.map_or(u32::MAX, |id| u32::from(id.0)));
                    for ab in &seat.basics {
                        h.u32(u32::from(ab.0));
                    }
                    h.u32(seat.ultimate.map_or(u32::MAX, |id| u32::from(id.0)));
                }
            }
            Stage::Strategy { ticks_left, result } => {
                h.u32(4);
                h.u32(*ticks_left);
                result.hash_into(&mut h);
            }
            Stage::PendingStart(result) => {
                h.u32(5);
                result.hash_into(&mut h);
            }
        }
        h.done()
    }

    fn enter_post_draft(&mut self, result: DraftComplete) {
        if self.strategy_ticks == 0 || self.only_bots() {
            self.stage = Stage::PendingStart(result);
        } else {
            self.stage = Stage::Strategy {
                ticks_left: self.strategy_ticks,
                result,
            };
        }
    }
}

impl DraftComplete {
    const fn empty() -> Self {
        Self {
            picks: Vec::new(),
            kits: None,
            gold_lost: Vec::new(),
        }
    }

    fn hash_into(&self, h: &mut Fnv) {
        for pick in &self.picks {
            h.u32(u32::from(pick.slot.0));
            h.u32(u32::from(pick.hero.0));
        }
        for &(slot, lost) in &self.gold_lost {
            h.u32(u32::from(slot.0));
            h.u32(lost as u32);
        }
    }
}

impl AllPickState {
    fn submit(
        &mut self,
        slot: SlotId,
        action: DraftAction,
    ) -> Result<Option<DraftComplete>, DraftSubmitError> {
        let Some(idx) = self.seats.iter().position(|s| s.seat.slot == slot) else {
            return Err(DraftSubmitError::NotApplicable);
        };
        match action {
            DraftAction::PickHero(hero) => {
                if !self.allowed.contains(&hero) {
                    return Err(DraftSubmitError::HeroNotAllowed(hero));
                }
                if self.seats[idx].locked {
                    return Err(DraftSubmitError::PickLocked);
                }
                if !self.same_heroes
                    && self
                        .seats
                        .iter()
                        .enumerate()
                        .any(|(other, s)| other != idx && s.hero == Some(hero))
                {
                    return Err(DraftSubmitError::HeroTaken(hero));
                }
                let seat = &mut self.seats[idx];
                seat.hero = Some(hero);
                if let AllPickStage::Late { elapsed_ticks, .. } = self.stage {
                    seat.locked = true;
                    seat.ready = true;
                    seat.late_secs = elapsed_ticks / TICKS_PER_SECOND;
                } else {
                    seat.ready = false;
                }
                Ok(self.all_locked_in().then(|| self.finish()))
            }
            DraftAction::SetReady(ready) => {
                let seat = &mut self.seats[idx];
                if seat.hero.is_none() {
                    return Err(DraftSubmitError::NoHeroPicked);
                }
                if !ready && matches!(self.stage, AllPickStage::Late { .. }) {
                    return Err(DraftSubmitError::PickLocked);
                }
                seat.ready = ready;
                if ready {
                    seat.locked = true;
                }
                Ok(self.all_locked_in().then(|| self.finish()))
            }
            _ => Err(DraftSubmitError::WrongMode),
        }
    }

    fn step(&mut self, rng: &mut ChaCha8Rng) -> Option<DraftComplete> {
        match self.stage {
            AllPickStage::Selecting { ticks_left } => {
                if ticks_left > 1 {
                    self.stage = AllPickStage::Selecting {
                        ticks_left: ticks_left - 1,
                    };
                    return None;
                }
                for seat in &mut self.seats {
                    seat.locked |= seat.hero.is_some();
                }
                if self.seats.iter().all(|s| s.hero.is_some()) {
                    return Some(self.finish());
                }
                if self.penalty_ticks == 0 {
                    self.draw_missing_picks(rng, 0);
                    return Some(self.finish());
                }
                self.stage = AllPickStage::Late {
                    elapsed_ticks: 0,
                    ticks_left: self.penalty_ticks,
                };
                None
            }
            AllPickStage::Late {
                elapsed_ticks,
                ticks_left,
            } => {
                let next_elapsed = elapsed_ticks.saturating_add(1);
                if ticks_left > 1 {
                    self.stage = AllPickStage::Late {
                        elapsed_ticks: next_elapsed,
                        ticks_left: ticks_left - 1,
                    };
                    return None;
                }
                let late_secs = next_elapsed / TICKS_PER_SECOND;
                self.draw_missing_picks(rng, late_secs);
                Some(self.finish())
            }
        }
    }

    fn all_locked_in(&self) -> bool {
        !self.seats.is_empty() && self.seats.iter().all(|s| s.hero.is_some() && s.ready)
    }

    fn draw_missing_picks(&mut self, rng: &mut ChaCha8Rng, late_secs: u32) {
        for idx in 0..self.seats.len() {
            let draw = rng.next_u32() as usize;
            if self.seats[idx].hero.is_some() {
                continue;
            }
            let free: Vec<HeroId> = self
                .allowed
                .iter()
                .copied()
                .filter(|&hero| {
                    self.same_heroes || !self.seats.iter().any(|s| s.hero == Some(hero))
                })
                .collect();
            let hero = free[draw % free.len()];
            let seat = &mut self.seats[idx];
            seat.hero = Some(hero);
            seat.locked = true;
            seat.ready = true;
            seat.late_secs = late_secs;
        }
    }

    fn finish(&self) -> DraftComplete {
        let mut picks = Vec::with_capacity(self.seats.len());
        let mut gold_lost = Vec::new();
        for seat in &self.seats {
            picks.push(Pick {
                slot: seat.seat.slot,
                team: seat.seat.team,
                hero: seat.hero.expect("completed all-pick seat has a hero"),
            });
            let lost = i32::try_from(seat.late_secs)
                .unwrap_or(i32::MAX)
                .saturating_mul(rules::PICK_PENALTY_GOLD_PER_SEC)
                .min(rules::STARTING_GOLD);
            if lost > 0 {
                gold_lost.push((seat.seat.slot, lost));
            }
        }
        DraftComplete {
            picks,
            kits: None,
            gold_lost,
        }
    }
}

impl CmState {
    fn submit(
        &mut self,
        slot: SlotId,
        action: DraftAction,
    ) -> Result<Option<DraftComplete>, DraftSubmitError> {
        let accepted = match action {
            DraftAction::SetCaptain(target) => self.draft.set_captain(slot, target),
            DraftAction::Ban(hero) => self.draft.ban(slot, hero),
            DraftAction::Draft(hero) => self.draft.pick(slot, hero),
            DraftAction::PickHero(hero) => self.draft.assign_hero(slot, hero),
            DraftAction::SetReady(_) | DraftAction::TakeAbility(_) => {
                return Err(DraftSubmitError::WrongMode);
            }
        };
        if !accepted {
            return Err(DraftSubmitError::NotApplicable);
        }
        Ok(self.draft.is_complete().then(|| self.finish()))
    }

    fn step(&mut self) -> Option<DraftComplete> {
        let delta = cm_tick_ms(self.cm_ticks);
        self.cm_ticks = self.cm_ticks.saturating_add(1);
        let _ = self.draft.advance(delta);
        self.draft.is_complete().then(|| self.finish())
    }

    fn finish(&self) -> DraftComplete {
        let mut picks: Vec<Pick> = self
            .draft
            .assignments()
            .map(|(slot, team, hero)| Pick {
                slot,
                team,
                hero: hero.expect("completed CM seat has a hero"),
            })
            .collect();
        picks.sort_by_key(|pick| pick.slot.0);
        DraftComplete {
            picks,
            kits: None,
            gold_lost: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duel_seats() -> Vec<DraftSeat> {
        vec![
            DraftSeat::player(SlotId(0), Team::Radiant),
            DraftSeat::player(SlotId(1), Team::Dire),
        ]
    }

    fn five_vs_five_seats() -> Vec<DraftSeat> {
        (0..10u8)
            .map(|i| DraftSeat::player(SlotId(i), if i < 5 { Team::Radiant } else { Team::Dire }))
            .collect()
    }

    #[test]
    fn rational_cm_tick_ms_has_zero_cumulative_drift_over_all_dota_windows() {
        for secs in [1u64, 10, 20, 30, 60, 130] {
            let ticks = secs * u64::from(TICKS_PER_SECOND);
            let total: u64 = (0..ticks).map(|t| u64::from(cm_tick_ms(t))).sum();
            assert_eq!(total, secs * 1_000, "drift at {secs}s");
        }
    }

    #[test]
    fn lobby_clock_ticks_match_dota_7029_constants() {
        assert_eq!(ALL_PICK_SELECT_TICKS, 2_250);
        assert_eq!(ALL_PICK_PENALTY_TICKS, 900);
        assert_eq!(STRATEGY_TICKS, 900);
        assert_eq!(AD_PICK_TIMEOUT_TICKS, 210);

        let clock = LobbyClock::start(100, ALL_PICK_SELECT_TICKS);
        assert_eq!(clock.due_tick(), Some(2_350));
        assert_eq!(clock.phase(100), PickPhase::Selecting { left_ms: 75_000 });
        assert!(!clock.is_past_selection());

        let late = LobbyClock::run_out(2_350, ALL_PICK_PENALTY_TICKS);
        assert_eq!(late.due_tick(), Some(3_250));
        assert!(late.is_past_selection());
        assert_eq!(late.late_secs(2_350 + 29), 0);
        assert_eq!(late.late_secs(2_350 + 30), 1);
        assert_eq!(late.late_secs(2_350 + 900), 30);
        assert_eq!(late.late_secs(2_350 + 9_000), 30);
        assert_eq!(late.phase(2_350 + 300), PickPhase::Late { left_ms: 20_000 });
    }

    #[test]
    fn all_pick_timeout_penalizes_late_gold_and_auto_picks_missing_seat() {
        let mut timings = AllPickTimings::standard(duel_seats());
        timings.select_ticks = 60;
        timings.penalty_ticks = 90;
        timings.strategy_ticks = 0;
        let secrets = MatchSecrets::from_seed(17);
        let mut draft = ActiveDraft::new_all_pick(&timings, &secrets).expect("valid ap");

        draft
            .submit(SlotId(0), DraftAction::PickHero(HeroId::LINA))
            .expect("seat 0 picks on time");
        // Advance through selection window (60 ticks).
        for _ in 0..60 {
            assert!(draft.step().is_none());
        }
        // Seat 0's pick is now locked; seat 1 is in Late penalty.
        assert_eq!(
            draft.submit(SlotId(0), DraftAction::PickHero(HeroId::SVEN)),
            Err(DraftSubmitError::PickLocked)
        );
        assert!(matches!(
            draft.draft_phase(),
            Some(DraftPhase::AllPick {
                selecting: false,
                ticks_left: 90,
                late_ticks: 0,
            })
        ));
        // Advance through 89 penalty ticks: still in Late.
        for _ in 0..89 {
            assert!(draft.step().is_none());
        }
        // 90th penalty tick completes and auto-picks seat 1 with 3s * 2g = 6g lost.
        let done = draft.step().expect("auto-pick completes draft");
        assert_eq!(done.picks.len(), 2);
        assert_eq!(done.picks[0].hero, HeroId::LINA);
        assert_ne!(done.picks[1].hero, HeroId::LINA);
        assert_eq!(done.gold_lost, vec![(SlotId(1), 6)]);
    }

    #[test]
    fn captains_mode_completes_deterministically_on_host_ticks() {
        let mut cfg = CaptainsModeConfig::standard(Team::Radiant);
        cfg.captain_pick_ms = 1_000;
        cfg.ban_phase1_ms = 1_000;
        cfg.ban_later_ms = 1_000;
        cfg.pick_ms = 1_000;
        cfg.reserve_ms = 0;
        cfg.hero_assign_ms = 1_000;
        let timings = CmTimings {
            seats: five_vs_five_seats(),
            allowed_heroes: None,
            config: Some(cfg),
            strategy_ticks: 0,
        };
        let secrets = MatchSecrets::from_seed(42);
        let mut draft = ActiveDraft::new_captains_mode(&timings, &secrets).expect("valid cm");
        // Total: 1s captain + 24 * 1s draft steps + 1s assign = 26s = 780 host ticks exact.
        for _ in 0..779 {
            assert!(draft.step().is_none());
        }
        let done = draft.step().expect("completes on tick 780");
        assert_eq!(done.picks.len(), 10);
    }

    #[test]
    fn ability_draft_completes_on_exact_timeout_ticks() {
        let mut timings = AdTimings::standard(duel_seats());
        timings.config.pick_timeout_ticks = 30;
        timings.strategy_ticks = 0;
        let secrets = MatchSecrets::from_seed(99);
        let mut draft = ActiveDraft::new_ability_draft(&timings, &secrets).expect("valid ad");
        // 5 rounds * 2 seats = 10 turns * 30 ticks = 300 ticks exact.
        for _ in 0..299 {
            assert!(draft.step().is_none());
        }
        let done = draft.step().expect("completes on tick 300");
        assert_eq!(done.picks.len(), 2);
        let kits = done.kits.expect("ad kits");
        assert_eq!(kits.len(), 2);
        assert!(kits.iter().all(|k| k.abilities.len() == 4));
    }
}
