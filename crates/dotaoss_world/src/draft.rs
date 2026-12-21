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
    AbilityDraftPool, AbilityDraftSnapshot, CaptainsModePhase, CaptainsModeState, DraftedKit,
    GameSpan, HeroId, MAX_SEATS, Pick, PickPhase, SlotId, Team, TickRate, Ticks,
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

/// Starting gold lost for picking `late_secs` whole seconds into the late-pick penalty window.
#[inline]
pub const fn late_pick_gold_lost(late_secs: u32) -> i32 {
    let secs = if late_secs > i32::MAX as u32 {
        i32::MAX
    } else {
        late_secs as i32
    };
    let lost = secs.saturating_mul(rules::PICK_PENALTY_GOLD_PER_SEC);
    if lost > rules::STARTING_GOLD {
        rules::STARTING_GOLD
    } else {
        lost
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
    /// When `Some`, every seat is forced onto this hero as soon as it is held (or immediately in
    /// non-waiting drafts), matching single-hero `same_heroes` modes.
    pub forced_hero: Option<HeroId>,
    /// Preferred hero assigned to unpicked seats on an operator-forced start (e.g. SoloMid).
    /// Natural late-pick timeouts ignore this and draw uniformly from free allowed heroes.
    pub default_hero: Option<HeroId>,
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
            forced_hero: None,
            default_hero: None,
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

pub use dotaoss_proto::{DraftAction, MatchAction};

/// Current draft sub-phase exposed via [`crate::Phase::Draft`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftPhase {
    /// Lobby is open and waiting for required seats to connect before the draft clock starts.
    Waiting,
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
            Self::DuplicateSeat(slot) => write!(f, "duplicate draft seat slot {}", slot.index()),
            Self::InvalidTeam { slot, team } => {
                write!(f, "draft seat {} has invalid team {team:?}", slot.index())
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
    pub cm_draft: Option<Box<CaptainsModeDraft>>,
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
    forced_hero: Option<HeroId>,
    default_hero: Option<HeroId>,
    select_ticks: u32,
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
    Waiting(ModeState),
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

fn validate_and_sort_seats(seats: &[DraftSeat]) -> Result<Vec<DraftSeat>, DraftSetupError> {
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
    let mut sorted = seats.to_vec();
    sorted.sort_by_key(|seat| seat.slot.index());
    Ok(sorted)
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
        waiting: bool,
    ) -> Result<Self, DraftSetupError> {
        let sorted_seats = validate_and_sort_seats(&timings.seats)?;
        let min_heroes = if timings.same_heroes {
            1
        } else {
            sorted_seats.len()
        };
        let allowed = resolve_hero_pool(timings.allowed_heroes.as_deref(), min_heroes)?;
        if let Some(forced) = timings.forced_hero {
            if hero_def(forced).is_none() {
                return Err(DraftSetupError::UnknownHero(forced));
            }
            if !allowed.contains(&forced) {
                return Err(DraftSetupError::PoolTooSmall {
                    available: allowed.len(),
                    required: min_heroes,
                });
            }
        }
        let mut hero_rng = secrets.hero_stream();
        let seats: Vec<AllPickSeat> = sorted_seats
            .iter()
            .copied()
            .map(|seat| {
                if seat.dummy {
                    AllPickSeat {
                        seat,
                        hero: Some(timings.forced_hero.unwrap_or(crate::lobby::DUMMY_HERO)),
                        locked: true,
                        ready: true,
                        late_secs: 0,
                    }
                } else if !waiting && let Some(forced) = timings.forced_hero {
                    AllPickSeat {
                        seat,
                        hero: Some(forced),
                        locked: true,
                        ready: true,
                        late_secs: 0,
                    }
                } else {
                    AllPickSeat {
                        seat,
                        hero: None,
                        locked: false,
                        ready: false,
                        late_secs: 0,
                    }
                }
            })
            .collect();
        let initial_stage = if timings.select_ticks > 0 {
            AllPickStage::Selecting {
                ticks_left: timings.select_ticks,
            }
        } else {
            AllPickStage::Late {
                elapsed_ticks: 0,
                ticks_left: timings.penalty_ticks,
            }
        };
        let mut ap = AllPickState {
            seats,
            allowed,
            same_heroes: timings.same_heroes,
            forced_hero: timings.forced_hero,
            default_hero: timings.default_hero,
            select_ticks: timings.select_ticks,
            penalty_ticks: timings.penalty_ticks,
            stage: initial_stage,
        };
        let stage = if waiting {
            Stage::Waiting(ModeState::AllPick(ap))
        } else if ap.all_locked_in() {
            Self::post_draft_stage(timings.strategy_ticks, &sorted_seats, ap.finish())
        } else if timings.select_ticks == 0 && timings.penalty_ticks == 0 {
            ap.draw_missing_picks(&mut hero_rng, 0, None);
            Self::post_draft_stage(timings.strategy_ticks, &sorted_seats, ap.finish())
        } else {
            Stage::Drafting(ModeState::AllPick(ap))
        };
        Ok(Self {
            seats: sorted_seats,
            strategy_ticks: timings.strategy_ticks,
            hero_rng,
            stage,
        })
    }

    pub(crate) fn new_captains_mode(
        timings: &CmTimings,
        secrets: &MatchSecrets,
        waiting: bool,
    ) -> Result<Self, DraftSetupError> {
        let sorted_seats = validate_and_sort_seats(&timings.seats)?;
        let allowed = resolve_hero_pool(
            timings.allowed_heroes.as_deref(),
            dotaoss_core::CM_DRAFT_STEPS,
        )?;
        let mut hero_rng = secrets.hero_stream();
        let cm_seed = hero_rng.next_u64();
        let cfg = timings
            .config
            .unwrap_or_else(|| CaptainsModeConfig::from_seed(cm_seed));
        let draft = CaptainsModeDraft::from_seats(
            cfg,
            cm_seed,
            allowed,
            sorted_seats.iter().map(|s| (s.slot, s.team)),
        )
        .map_err(DraftSetupError::CaptainsMode)?;
        let mode = ModeState::CaptainsMode(Box::new(CmState { draft, cm_ticks: 0 }));
        Ok(Self {
            seats: sorted_seats,
            strategy_ticks: timings.strategy_ticks,
            hero_rng,
            stage: if waiting {
                Stage::Waiting(mode)
            } else {
                Stage::Drafting(mode)
            },
        })
    }

    pub(crate) fn new_ability_draft(
        timings: &AdTimings,
        secrets: &MatchSecrets,
        waiting: bool,
    ) -> Result<Self, DraftSetupError> {
        let sorted_seats = validate_and_sort_seats(&timings.seats)?;
        let mut ad_rng = secrets.draft_rng();
        let seat_pairs: Vec<(SlotId, Team)> =
            sorted_seats.iter().map(|s| (s.slot, s.team)).collect();
        let session = AbilityDraftSession::new(&mut ad_rng, &seat_pairs, timings.config)
            .map_err(DraftSetupError::AbilityDraft)?;
        let mode = ModeState::AbilityDraft(Box::new(AdState {
            session,
            rng: ad_rng,
        }));
        Ok(Self {
            seats: sorted_seats,
            strategy_ticks: timings.strategy_ticks,
            hero_rng: secrets.hero_stream(),
            stage: if waiting {
                Stage::Waiting(mode)
            } else {
                Stage::Drafting(mode)
            },
        })
    }

    pub(crate) fn seats(&self) -> &[DraftSeat] {
        &self.seats
    }

    pub(crate) fn is_waiting(&self) -> bool {
        matches!(self.stage, Stage::Waiting(_))
    }

    pub(crate) fn is_pending_start(&self) -> bool {
        matches!(self.stage, Stage::PendingStart(_))
    }

    pub(crate) fn is_only_bots(&self) -> bool {
        !self.seats.is_empty() && self.seats.iter().all(|s| s.bot || s.dummy)
    }

    pub(crate) fn take_pending_start(&mut self) -> Option<DraftComplete> {
        if !matches!(self.stage, Stage::PendingStart(_)) {
            return None;
        }
        let placeholder = Stage::PendingStart(DraftComplete::empty());
        match core::mem::replace(&mut self.stage, placeholder) {
            Stage::PendingStart(done) => Some(done),
            other => {
                self.stage = other;
                None
            }
        }
    }

    /// Transitions a waiting lobby into active drafting (or directly into post-draft if all
    /// seats are already locked & ready, or if both select and penalty clocks are zero).
    pub(crate) fn begin_draft(&mut self) -> bool {
        if !matches!(self.stage, Stage::Waiting(_)) {
            return false;
        }
        let placeholder = Stage::PendingStart(DraftComplete::empty());
        let Stage::Waiting(mode) = core::mem::replace(&mut self.stage, placeholder) else {
            return false;
        };
        match mode {
            ModeState::AllPick(mut ap) => {
                if let Some(forced) = ap.forced_hero {
                    for seat in &mut ap.seats {
                        if seat.hero.is_none() {
                            seat.hero = Some(forced);
                            seat.locked = true;
                            seat.ready = true;
                        }
                    }
                }
                if ap.all_locked_in() {
                    let result = ap.finish();
                    self.stage = Self::post_draft_stage(self.strategy_ticks, &self.seats, result);
                } else if ap.select_ticks == 0 && ap.penalty_ticks == 0 {
                    ap.draw_missing_picks(&mut self.hero_rng, 0, None);
                    let result = ap.finish();
                    self.stage = Self::post_draft_stage(self.strategy_ticks, &self.seats, result);
                } else {
                    self.stage = Stage::Drafting(ModeState::AllPick(ap));
                }
            }
            other => {
                self.stage = Stage::Drafting(other);
            }
        }
        true
    }

    /// Assigns a forced hero to `slot` (locked and ready) during All Pick waiting/drafting.
    pub(crate) fn force_seat_hero(&mut self, slot: SlotId, hero: HeroId) {
        let (waiting, ap) = match &mut self.stage {
            Stage::Waiting(ModeState::AllPick(ap)) => (true, ap),
            Stage::Drafting(ModeState::AllPick(ap)) => (false, ap),
            _ => return,
        };
        if let Some(seat) = ap.seats.iter_mut().find(|s| s.seat.slot == slot) {
            seat.hero = Some(hero);
            seat.locked = true;
            seat.ready = true;
        }
        if !waiting && ap.all_locked_in() {
            let result = ap.finish();
            self.enter_post_draft(result);
        }
    }

    /// Clears a forced hero assignment (used when lobby greeting rolls back before seating).
    pub(crate) fn clear_forced_seat(&mut self, slot: SlotId) {
        if let Stage::Waiting(ModeState::AllPick(ap)) | Stage::Drafting(ModeState::AllPick(ap)) =
            &mut self.stage
            && let Some(seat) = ap.seats.iter_mut().find(|s| s.seat.slot == slot)
        {
            seat.hero = None;
            seat.locked = false;
            seat.ready = false;
        }
    }

    /// Clears readiness and bot role for a lobby seat whose holder disconnected before start.
    /// Keeps any hero pick and lock state intact.
    pub(crate) fn release_seat(&mut self, slot: SlotId) {
        if let Some(seat) = self.seats.iter_mut().find(|s| s.slot == slot) {
            seat.bot = false;
        }
        if let Stage::Waiting(ModeState::AllPick(ap)) | Stage::Drafting(ModeState::AllPick(ap)) =
            &mut self.stage
            && let Some(seat) = ap.seats.iter_mut().find(|s| s.seat.slot == slot)
        {
            seat.seat.bot = false;
            seat.ready = false;
        }
    }

    /// Updates whether `slot` is held by a bot (bot-only lobbies skip Strategy).
    pub(crate) fn set_seat_bot(&mut self, slot: SlotId, bot: bool) {
        if let Some(seat) = self.seats.iter_mut().find(|s| s.slot == slot) {
            seat.bot = bot;
        }
        if let Stage::Waiting(ModeState::AllPick(ap)) | Stage::Drafting(ModeState::AllPick(ap)) =
            &mut self.stage
            && let Some(seat) = ap.seats.iter_mut().find(|s| s.seat.slot == slot)
        {
            seat.seat.bot = bot;
        }
    }

    /// Truncates an All Pick lobby in `Waiting` to the first `keep_len` seats (`seated_start`).
    pub(crate) fn truncate_seats(&mut self, keep_len: usize) -> bool {
        if keep_len == 0 || keep_len > self.seats.len() {
            return false;
        }
        let Stage::Waiting(ModeState::AllPick(ap)) = &mut self.stage else {
            return false;
        };
        self.seats.truncate(keep_len);
        ap.seats.truncate(keep_len);
        true
    }

    /// Forces the draft / strategy phase into `PendingStart` without spawning tick 0 yet.
    pub(crate) fn force_complete_to_pending(&mut self) {
        let done = self.force_complete();
        self.stage = Stage::PendingStart(done);
    }

    /// Forces the draft / strategy phase to complete immediately (operator `start_after` deadline),
    /// preferring `default_hero` for any unpicked All Pick seat when configured.
    pub(crate) fn force_complete(&mut self) -> DraftComplete {
        let placeholder = Stage::PendingStart(DraftComplete::empty());
        match core::mem::replace(&mut self.stage, placeholder) {
            Stage::PendingStart(done) | Stage::Strategy { result: done, .. } => done,
            Stage::Waiting(mode) | Stage::Drafting(mode) => match mode {
                ModeState::AllPick(mut ap) => {
                    let late_secs = match ap.stage {
                        AllPickStage::Late { elapsed_ticks, .. } => {
                            elapsed_ticks / TICKS_PER_SECOND
                        }
                        AllPickStage::Selecting { .. } => 0,
                    };
                    let default = ap.default_hero;
                    ap.draw_missing_picks(&mut self.hero_rng, late_secs, default);
                    ap.finish()
                }
                ModeState::CaptainsMode(mut cm) => {
                    while !cm.draft.is_complete() {
                        let Some(step_ms) = cm.draft.next_clock_boundary_ms() else {
                            break;
                        };
                        let _ = cm.draft.advance(step_ms.max(1));
                    }
                    cm.finish()
                }
                ModeState::AbilityDraft(mut ad) => {
                    while !ad.session.is_complete() {
                        let _ = ad.session.tick(&mut ad.rng);
                    }
                    let (picks, kits) = ad
                        .session
                        .finish()
                        .expect("force-completed ability draft must finish cleanly");
                    DraftComplete {
                        picks,
                        kits: Some(kits),
                        gold_lost: Vec::new(),
                        cm_draft: None,
                    }
                }
            },
        }
    }

    /// Host ticks remaining until the next draft/strategy phase boundary, if any.
    pub(crate) fn ticks_until_next_boundary(&self) -> Option<u32> {
        match &self.stage {
            Stage::Waiting(_) => None,
            Stage::PendingStart(_) => Some(0),
            Stage::Strategy { ticks_left, .. } => Some(*ticks_left),
            Stage::Drafting(mode) => match mode {
                ModeState::AllPick(ap) => Some(match ap.stage {
                    AllPickStage::Selecting { ticks_left }
                    | AllPickStage::Late { ticks_left, .. } => ticks_left,
                }),
                ModeState::CaptainsMode(cm) => cm.draft.next_clock_boundary_ms().map(|ms| {
                    let num = u64::from(ms).saturating_mul(u64::from(TICKS_PER_SECOND));
                    u32::try_from(num.div_ceil(1_000)).unwrap_or(u32::MAX)
                }),
                ModeState::AbilityDraft(ad) => Some(ad.session.ticks_remaining()),
            },
        }
    }

    pub(crate) fn seat_state(&self, slot: SlotId) -> Option<(Option<HeroId>, bool)> {
        match &self.stage {
            Stage::Waiting(ModeState::AllPick(ap)) | Stage::Drafting(ModeState::AllPick(ap)) => ap
                .seats
                .iter()
                .find(|s| s.seat.slot == slot)
                .map(|s| (s.hero, s.ready)),
            Stage::Waiting(ModeState::CaptainsMode(_))
            | Stage::Waiting(ModeState::AbilityDraft(_)) => self
                .seats
                .iter()
                .find(|s| s.slot == slot)
                .map(|_| (None, false)),
            Stage::Drafting(ModeState::CaptainsMode(cm)) => {
                let _team = cm.draft.team_of(slot)?;
                let hero = cm.draft.assigned_hero(slot);
                Some((hero, hero.is_some()))
            }
            Stage::Drafting(ModeState::AbilityDraft(ad)) => ad
                .session
                .snapshot()
                .seats
                .into_iter()
                .find(|s| s.slot == slot)
                .map(|s| {
                    let complete = s.hero.is_some() && s.basics.len() == 3 && s.ultimate.is_some();
                    (s.hero, complete)
                }),
            Stage::Strategy { result, .. } | Stage::PendingStart(result) => result
                .picks
                .iter()
                .find(|pick| pick.slot == slot)
                .map(|pick| (Some(pick.hero), true)),
        }
    }

    pub(crate) fn draft_phase(&self) -> Option<DraftPhase> {
        match &self.stage {
            Stage::Waiting(_) => Some(DraftPhase::Waiting),
            Stage::Drafting(mode) => match mode {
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
                ModeState::AbilityDraft(ad) => {
                    Some(DraftPhase::AbilityDraft(ad.session.snapshot()))
                }
            },
            Stage::Strategy { .. } | Stage::PendingStart(_) => None,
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
            Stage::Waiting(ModeState::AllPick(ap)) | Stage::Drafting(ModeState::AllPick(ap)) => ap
                .seats
                .iter()
                .find(|s| s.seat.slot == slot)
                .and_then(|s| s.hero.map(|hero| (s.seat.team, hero))),
            Stage::Waiting(_) => None,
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

    /// Wire [`PickPhase`] projection for `ServerMsg::LobbyState`.
    pub(crate) fn draft_pick_phase(&self) -> PickPhase {
        let ticks_span = |ticks: u32| match TickRate::DOTA.span(Ticks::new(ticks)) {
            Ok(span) => span,
            Err(_) => GameSpan::from_millis(u32::MAX),
        };
        match &self.stage {
            Stage::Waiting(_) => PickPhase::Waiting,
            Stage::Drafting(mode) => match mode {
                ModeState::AllPick(ap) => match ap.stage {
                    AllPickStage::Selecting { ticks_left } => PickPhase::Selecting {
                        left: ticks_span(ticks_left),
                    },
                    AllPickStage::Late { ticks_left, .. } => PickPhase::Late {
                        left: ticks_span(ticks_left),
                    },
                },
                ModeState::CaptainsMode(cm) => cm.draft.state().map_or(
                    PickPhase::Tactical {
                        left: GameSpan::ZERO,
                    },
                    |state| PickPhase::CaptainsMode(Box::new(state)),
                ),
                ModeState::AbilityDraft(ad) => {
                    PickPhase::AbilityDraft(Box::new(ad.session.snapshot()))
                }
            },
            Stage::Strategy { ticks_left, .. } => PickPhase::Tactical {
                left: ticks_span(*ticks_left),
            },
            Stage::PendingStart(_) => PickPhase::Tactical {
                left: GameSpan::ZERO,
            },
        }
    }

    pub(crate) fn cm_draft(&self) -> Option<&CaptainsModeDraft> {
        match &self.stage {
            Stage::Waiting(ModeState::CaptainsMode(cm))
            | Stage::Drafting(ModeState::CaptainsMode(cm)) => Some(&cm.draft),
            Stage::Strategy { result, .. } | Stage::PendingStart(result) => {
                result.cm_draft.as_deref()
            }
            _ => None,
        }
    }

    pub(crate) fn ability_draft_pool(&self) -> Option<&AbilityDraftPool> {
        match &self.stage {
            Stage::Waiting(ModeState::AbilityDraft(ad))
            | Stage::Drafting(ModeState::AbilityDraft(ad)) => Some(ad.session.pool()),
            _ => None,
        }
    }

    pub(crate) fn submit(
        &mut self,
        slot: SlotId,
        action: DraftAction,
    ) -> Result<(), DraftSubmitError> {
        match &mut self.stage {
            Stage::Waiting(ModeState::AllPick(ap)) => {
                let _ = ap.submit(slot, action)?;
                Ok(())
            }
            Stage::Waiting(_) => Err(DraftSubmitError::NotApplicable),
            Stage::Drafting(mode) => {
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
                                    cm_draft: None,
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
            Stage::Strategy { .. } | Stage::PendingStart(_) => Err(DraftSubmitError::NotInDraft),
        }
    }

    /// Advances the draft or strategy countdown by one 30 Hz host tick into `PendingStart` when
    /// complete, without consuming the pending result.
    pub(crate) fn step_to_pending(&mut self) {
        if matches!(self.stage, Stage::Waiting(_) | Stage::PendingStart(_)) {
            return;
        }
        let placeholder = Stage::PendingStart(DraftComplete::empty());
        match core::mem::replace(&mut self.stage, placeholder) {
            Stage::Waiting(mode) => {
                self.stage = Stage::Waiting(mode);
            }
            Stage::PendingStart(result) => {
                self.stage = Stage::PendingStart(result);
            }
            Stage::Strategy { ticks_left, result } => {
                if ticks_left > 1 {
                    self.stage = Stage::Strategy {
                        ticks_left: ticks_left - 1,
                        result,
                    };
                } else {
                    self.stage = Stage::PendingStart(result);
                }
            }
            Stage::Drafting(mut mode) => {
                let finished = match &mut mode {
                    ModeState::AllPick(ap) => ap.step(&mut self.hero_rng),
                    ModeState::CaptainsMode(cm) => cm.step(),
                    ModeState::AbilityDraft(ad) => {
                        let _ = ad.session.tick(&mut ad.rng);
                        ad.session.is_complete().then(|| {
                            let (picks, kits) = ad
                                .session
                                .finish()
                                .expect("completed ability draft must finish cleanly");
                            DraftComplete {
                                picks,
                                kits: Some(kits),
                                gold_lost: Vec::new(),
                                cm_draft: None,
                            }
                        })
                    }
                };
                match finished {
                    None => {
                        self.stage = Stage::Drafting(mode);
                    }
                    Some(result) => {
                        self.stage =
                            Self::post_draft_stage(self.strategy_ticks, &self.seats, result);
                    }
                }
            }
        }
    }

    /// Advances the draft or strategy countdown by one 30 Hz host tick.
    /// Returns `Some(DraftComplete)` on the tick the world should be spawned at tick 0.
    pub(crate) fn step(&mut self) -> Option<DraftComplete> {
        self.step_to_pending();
        self.take_pending_start()
    }

    pub(crate) fn hash(&self) -> u64 {
        self.hash_with(true)
    }

    /// Structural draft hash excluding running countdowns so server broadcasts only fire on real
    /// state changes plus the periodic timer.
    pub(crate) fn broadcast_hash(&self) -> u64 {
        self.hash_with(false)
    }

    fn hash_with(&self, include_countdowns: bool) -> u64 {
        let mut h = Fnv::new();
        h.u32(self.strategy_ticks);
        for seat in &self.seats {
            h.u32(u32::from(seat.slot.index()));
            h.u32(u32::from(seat.team == Team::Dire));
        }
        match &self.stage {
            Stage::Waiting(mode) => {
                h.u32(0);
                match mode {
                    ModeState::AllPick(ap) => Self::hash_all_pick(&mut h, ap, include_countdowns),
                    ModeState::CaptainsMode(cm) => {
                        Self::hash_captains_mode(&mut h, cm, include_countdowns);
                    }
                    ModeState::AbilityDraft(ad) => {
                        Self::hash_ability_draft(&mut h, ad, include_countdowns);
                    }
                }
            }
            Stage::Drafting(ModeState::AllPick(ap)) => {
                Self::hash_all_pick(&mut h, ap, include_countdowns);
            }
            Stage::Drafting(ModeState::CaptainsMode(cm)) => {
                Self::hash_captains_mode(&mut h, cm, include_countdowns);
            }
            Stage::Drafting(ModeState::AbilityDraft(ad)) => {
                Self::hash_ability_draft(&mut h, ad, include_countdowns);
            }
            Stage::Strategy { ticks_left, result } => {
                h.u32(4);
                if include_countdowns {
                    h.u32(*ticks_left);
                }
                result.hash_into(&mut h);
            }
            Stage::PendingStart(result) => {
                h.u32(5);
                result.hash_into(&mut h);
            }
        }
        h.done()
    }

    fn hash_all_pick(h: &mut Fnv, ap: &AllPickState, include_countdowns: bool) {
        h.u32(1);
        match ap.stage {
            AllPickStage::Selecting { ticks_left } => {
                h.u32(0);
                if include_countdowns {
                    h.u32(ticks_left);
                }
            }
            AllPickStage::Late {
                elapsed_ticks,
                ticks_left,
            } => {
                h.u32(1);
                if include_countdowns {
                    h.u32(elapsed_ticks);
                    h.u32(ticks_left);
                }
            }
        }
        for seat in &ap.seats {
            h.u32(seat.hero.map_or(u32::MAX, |id| u32::from(id.0)));
            h.u32(u32::from(seat.locked) | (u32::from(seat.ready) << 1));
            h.u32(seat.late_secs);
        }
    }

    fn hash_captains_mode(h: &mut Fnv, cm: &CmState, include_countdowns: bool) {
        h.u32(2);
        if include_countdowns {
            h.u64(cm.cm_ticks);
        }
        if let Some(state) = cm.draft.state() {
            match state.phase {
                CaptainsModePhase::Intro => h.u32(0),
                CaptainsModePhase::CaptainPick => h.u32(1),
                CaptainsModePhase::Ban { index, team } => {
                    h.u32(2);
                    h.u32(u32::from(index));
                    h.u32(u32::from(team == Team::Dire));
                }
                CaptainsModePhase::Pick { index, team } => {
                    h.u32(3);
                    h.u32(u32::from(index));
                    h.u32(u32::from(team == Team::Dire));
                }
                CaptainsModePhase::HeroAssign => h.u32(4),
            }
            h.u32(u32::from(state.first_pick == Team::Dire));
            h.u32(
                state
                    .radiant_captain
                    .map_or(u32::MAX, |s| u32::from(s.index())),
            );
            h.u32(
                state
                    .dire_captain
                    .map_or(u32::MAX, |s| u32::from(s.index())),
            );
            if include_countdowns {
                h.u32(state.phase_left.millis());
                h.u32(state.radiant_reserve.millis());
                h.u32(state.dire_reserve.millis());
            }
            h.u32(state.bans.len() as u32);
            for hero in &state.bans {
                h.u32(u32::from(hero.0));
            }
            h.u32(state.radiant_picks.len() as u32);
            for hero in &state.radiant_picks {
                h.u32(u32::from(hero.0));
            }
            h.u32(state.dire_picks.len() as u32);
            for hero in &state.dire_picks {
                h.u32(u32::from(hero.0));
            }
        }
        for (slot, team, hero) in cm.draft.assignments() {
            h.u32(u32::from(slot.index()));
            h.u32(u32::from(team == Team::Dire));
            h.u32(hero.map_or(u32::MAX, |id| u32::from(id.0)));
        }
    }

    fn hash_ability_draft(h: &mut Fnv, ad: &AdState, include_countdowns: bool) {
        h.u32(3);
        h.u32(u32::from(ad.session.current_turn()));
        if include_countdowns {
            h.u32(ad.session.ticks_remaining());
        }
        for seat in &ad.session.snapshot().seats {
            h.u32(seat.hero.map_or(u32::MAX, |id| u32::from(id.0)));
            for ab in &seat.basics {
                h.u32(u32::from(ab.0));
            }
            h.u32(seat.ultimate.map_or(u32::MAX, |id| u32::from(id.0)));
        }
    }

    fn post_draft_stage(strategy_ticks: u32, seats: &[DraftSeat], result: DraftComplete) -> Stage {
        let only_bots = !seats.is_empty() && seats.iter().all(|s| s.bot || s.dummy);
        if strategy_ticks == 0 || only_bots {
            Stage::PendingStart(result)
        } else {
            Stage::Strategy {
                ticks_left: strategy_ticks,
                result,
            }
        }
    }

    fn enter_post_draft(&mut self, result: DraftComplete) {
        self.stage = Self::post_draft_stage(self.strategy_ticks, &self.seats, result);
    }
}

impl DraftComplete {
    const fn empty() -> Self {
        Self {
            picks: Vec::new(),
            kits: None,
            gold_lost: Vec::new(),
            cm_draft: None,
        }
    }

    fn hash_into(&self, h: &mut Fnv) {
        h.u32(self.picks.len() as u32);
        for pick in &self.picks {
            h.u32(u32::from(pick.slot.index()));
            h.u32(u32::from(pick.hero.0));
        }
        h.u32(self.gold_lost.len() as u32);
        for &(slot, lost) in &self.gold_lost {
            h.u32(u32::from(slot.index()));
            h.u32(lost as u32);
        }
        if let Some(kits) = &self.kits {
            h.u32(kits.len() as u32);
            for kit in kits {
                h.u32(u32::from(kit.slot.index()));
                h.u32(kit.abilities.len() as u32);
                for ab in &kit.abilities {
                    h.u32(u32::from(ab.0));
                }
            }
        } else {
            h.u32(0);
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
                    self.draw_missing_picks(rng, 0, None);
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
                self.draw_missing_picks(rng, late_secs, None);
                Some(self.finish())
            }
        }
    }

    fn all_locked_in(&self) -> bool {
        !self.seats.is_empty() && self.seats.iter().all(|s| s.hero.is_some() && s.ready)
    }

    fn draw_missing_picks(
        &mut self,
        rng: &mut ChaCha8Rng,
        late_secs: u32,
        default_hero: Option<HeroId>,
    ) {
        for idx in 0..self.seats.len() {
            let draw = rng.next_u32() as usize;
            if self.seats[idx].hero.is_some() {
                continue;
            }
            let preferred = default_hero.filter(|&hero| {
                self.allowed.contains(&hero)
                    && (self.same_heroes || !self.seats.iter().any(|s| s.hero == Some(hero)))
            });
            let hero = match preferred {
                Some(hero) => hero,
                None => {
                    let free: Vec<HeroId> = self
                        .allowed
                        .iter()
                        .copied()
                        .filter(|&hero| {
                            self.same_heroes || !self.seats.iter().any(|s| s.hero == Some(hero))
                        })
                        .collect();
                    free[draw % free.len()]
                }
            };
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
            let lost = late_pick_gold_lost(seat.late_secs);
            if lost > 0 {
                gold_lost.push((seat.seat.slot, lost));
            }
        }
        picks.sort_by_key(|pick| pick.slot.index());
        gold_lost.sort_by_key(|(slot, _)| slot.index());
        DraftComplete {
            picks,
            kits: None,
            gold_lost,
            cm_draft: None,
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
            DraftAction::SetCaptain(target) => self.draft.set_captain(slot, target.slot()),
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
        picks.sort_by_key(|pick| pick.slot.index());
        DraftComplete {
            picks,
            kits: None,
            gold_lost: Vec::new(),
            cm_draft: Some(Box::new(self.draft.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duel_seats() -> Vec<DraftSeat> {
        vec![
            DraftSeat::player(SlotId::of::<0>(), Team::Radiant),
            DraftSeat::player(SlotId::of::<1>(), Team::Dire),
        ]
    }

    fn five_vs_five_seats() -> Vec<DraftSeat> {
        (0..10u8)
            .map(|i| {
                DraftSeat::player(
                    SlotId::new(i).expect("slot fits"),
                    if i < 5 { Team::Radiant } else { Team::Dire },
                )
            })
            .collect()
    }

    #[test]
    fn draft_timing_constants_match_dota_7029() {
        assert_eq!(ALL_PICK_SELECT_TICKS, 2_250);
        assert_eq!(ALL_PICK_PENALTY_TICKS, 900);
        assert_eq!(STRATEGY_TICKS, 900);
        assert_eq!(AD_PICK_TIMEOUT_TICKS, 210);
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
    fn all_pick_timeout_penalizes_late_gold_and_auto_picks_missing_seat() {
        let mut timings = AllPickTimings::standard(duel_seats());
        timings.select_ticks = 60;
        timings.penalty_ticks = 90;
        timings.strategy_ticks = 0;
        let secrets = MatchSecrets::from_seed(17);
        let mut draft = ActiveDraft::new_all_pick(&timings, &secrets, false).expect("valid ap");

        draft
            .submit(SlotId::of::<0>(), DraftAction::PickHero(HeroId::LINA))
            .expect("seat 0 picks on time");
        // Advance through selection window (60 ticks).
        for _ in 0..60 {
            assert!(draft.step().is_none());
        }
        // Seat 0's pick is now locked; seat 1 is in Late penalty.
        assert_eq!(
            draft.submit(SlotId::of::<0>(), DraftAction::PickHero(HeroId::SVEN)),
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
        assert_eq!(done.gold_lost, vec![(SlotId::of::<1>(), 6)]);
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
        let mut draft =
            ActiveDraft::new_captains_mode(&timings, &secrets, false).expect("valid cm");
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
        let mut draft =
            ActiveDraft::new_ability_draft(&timings, &secrets, false).expect("valid ad");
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
