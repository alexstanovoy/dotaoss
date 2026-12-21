//! Pure, deterministic Dota 2 7.42a (build 6997) Captains Mode (`GAMEMODE_CM`) draft state machine.
//!
//! No I/O, no wall clock, and no ambient randomness: elapsed time enters via
//! [`CaptainsModeDraft::advance`] and all tie-breaking/random fallback draws come
//! from the caller-supplied seed.

use core::fmt;

use dotaoss_proto::{
    CaptainsModePhase, CaptainsModeState, GameSpan, HeroId, SlotId, Team,
    limits::{MAX_CM_BANS, MAX_CM_TEAM_PICKS},
};

/// Total ban turns in a 7.42a Captains Mode draft (7 per side).
pub const CM_BANS_TOTAL: usize = MAX_CM_BANS;
/// Heroes drafted into each team's pool.
pub const CM_TEAM_PICKS: usize = MAX_CM_TEAM_PICKS;
/// Total sequential draft turns (14 bans + 10 picks).
pub const CM_DRAFT_STEPS: usize = CM_BANS_TOTAL + 2 * CM_TEAM_PICKS;

/// Default intro duration before captain selection (live 7.42a transitions straight into CaptainPick).
pub const CM_INTRO_MS: u32 = 0;
/// Captain claim window (`dota_cm_captain_pick_time = 10` in Dota 7.42a).
pub const CM_CAPTAIN_PICK_MS: u32 = 10_000;
/// Base time per ban in Phase 1 (`BAN1..=BAN7`: 20 seconds in Dota 7.42a).
pub const CM_BAN_PHASE1_MS: u32 = 20_000;
/// Base time per ban in Phases 2 and 3 (`BAN8..=BAN14`: 30 seconds in Dota 7.42a).
pub const CM_BAN_LATER_MS: u32 = 30_000;
/// Base time per hero pick (`SELECT1..=SELECT10`: 30 seconds in Dota 7.42a).
pub const CM_PICK_MS: u32 = 30_000;
/// Per-team reserve time pool across the entire draft (130 seconds in Dota 7.42a).
pub const CM_RESERVE_MS: u32 = 130_000;
/// Hero assignment window (`HEROPICK_STATE_CM_PICK`: 60 seconds in Dota 7.42a).
pub const CM_HERO_ASSIGN_MS: u32 = 60_000;

/// Which relative draft side acts on a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DraftSide {
    /// Side that won the opening coinflip (acts first on `BAN1` and `SELECT1`).
    First,
    /// Side that acts second (`BAN3` and `SELECT2`).
    Second,
}

impl DraftSide {
    /// Resolves this relative side to a concrete [`Team`] given `first_pick`.
    pub const fn team(self, first_pick: Team) -> Team {
        match (self, first_pick) {
            (DraftSide::First, Team::Radiant) | (DraftSide::Second, Team::Dire) => Team::Radiant,
            _ => Team::Dire,
        }
    }
}

/// Action taken during one step of [`CM_DRAFT_ORDER`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DraftAction {
    /// Ban turn `0..14` (`HEROPICK_STATE_CM_BAN1..=BAN14`).
    Ban(u8),
    /// Pick turn `0..10` (`HEROPICK_STATE_CM_SELECT1..=SELECT10`).
    Pick(u8),
}

/// One step of the 24-turn Dota 7.42a Captains Mode draft schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DraftStep {
    pub action: DraftAction,
    pub side: DraftSide,
    pub base_ms: u32,
}

impl DraftStep {
    const fn ban(index: u8, side: DraftSide, base_ms: u32) -> Self {
        Self {
            action: DraftAction::Ban(index),
            side,
            base_ms,
        }
    }

    const fn pick(index: u8, side: DraftSide, base_ms: u32) -> Self {
        Self {
            action: DraftAction::Pick(index),
            side,
            base_ms,
        }
    }

    /// Converts this step to its wire [`CaptainsModePhase`].
    pub const fn phase(self, first_pick: Team) -> CaptainsModePhase {
        let team = self.side.team(first_pick);
        match self.action {
            DraftAction::Ban(index) => CaptainsModePhase::Ban { index, team },
            DraftAction::Pick(index) => CaptainsModePhase::Pick { index, team },
        }
    }
}

/// Exact Dota 2 7.42a (build 6997) Captains Mode draft sequence:
/// - Phase 1 Bans (7, 20s each): `F, F, S, S, F, S, S` (First: 3, Second: 4)
/// - Phase 1 Picks (2, 30s each): `F, S`
/// - Phase 2 Bans (3, 30s each): `F, F, S` (First: 2, Second: 1)
/// - Phase 2 Picks (6, 30s each): `S, F, F, S, S, F`
/// - Phase 3 Bans (4, 30s each): `F, S, F, S` (First: 2, Second: 2)
/// - Phase 3 Picks (2, 30s each): `F, S`
pub const CM_DRAFT_ORDER: [DraftStep; CM_DRAFT_STEPS] = [
    // Phase 1 Bans (BAN1..=BAN7)
    DraftStep::ban(0, DraftSide::First, CM_BAN_PHASE1_MS),
    DraftStep::ban(1, DraftSide::First, CM_BAN_PHASE1_MS),
    DraftStep::ban(2, DraftSide::Second, CM_BAN_PHASE1_MS),
    DraftStep::ban(3, DraftSide::Second, CM_BAN_PHASE1_MS),
    DraftStep::ban(4, DraftSide::First, CM_BAN_PHASE1_MS),
    DraftStep::ban(5, DraftSide::Second, CM_BAN_PHASE1_MS),
    DraftStep::ban(6, DraftSide::Second, CM_BAN_PHASE1_MS),
    // Phase 1 Picks (SELECT1..=SELECT2)
    DraftStep::pick(0, DraftSide::First, CM_PICK_MS),
    DraftStep::pick(1, DraftSide::Second, CM_PICK_MS),
    // Phase 2 Bans (BAN8..=BAN10)
    DraftStep::ban(7, DraftSide::First, CM_BAN_LATER_MS),
    DraftStep::ban(8, DraftSide::First, CM_BAN_LATER_MS),
    DraftStep::ban(9, DraftSide::Second, CM_BAN_LATER_MS),
    // Phase 2 Picks (SELECT3..=SELECT8)
    DraftStep::pick(2, DraftSide::Second, CM_PICK_MS),
    DraftStep::pick(3, DraftSide::First, CM_PICK_MS),
    DraftStep::pick(4, DraftSide::First, CM_PICK_MS),
    DraftStep::pick(5, DraftSide::Second, CM_PICK_MS),
    DraftStep::pick(6, DraftSide::Second, CM_PICK_MS),
    DraftStep::pick(7, DraftSide::First, CM_PICK_MS),
    // Phase 3 Bans (BAN11..=BAN14)
    DraftStep::ban(10, DraftSide::First, CM_BAN_LATER_MS),
    DraftStep::ban(11, DraftSide::Second, CM_BAN_LATER_MS),
    DraftStep::ban(12, DraftSide::First, CM_BAN_LATER_MS),
    DraftStep::ban(13, DraftSide::Second, CM_BAN_LATER_MS),
    // Phase 3 Picks (SELECT9..=SELECT10)
    DraftStep::pick(8, DraftSide::First, CM_PICK_MS),
    DraftStep::pick(9, DraftSide::Second, CM_PICK_MS),
];

const _: () = {
    let mut first_bans = 0usize;
    let mut second_bans = 0usize;
    let mut first_picks = 0usize;
    let mut second_picks = 0usize;
    let mut next_ban = 0u8;
    let mut next_pick = 0u8;
    let mut i = 0usize;
    while i < CM_DRAFT_ORDER.len() {
        let step = CM_DRAFT_ORDER[i];
        match step.action {
            DraftAction::Ban(idx) => {
                assert!(idx == next_ban);
                next_ban += 1;
                match step.side {
                    DraftSide::First => first_bans += 1,
                    DraftSide::Second => second_bans += 1,
                }
            }
            DraftAction::Pick(idx) => {
                assert!(idx == next_pick);
                next_pick += 1;
                match step.side {
                    DraftSide::First => first_picks += 1,
                    DraftSide::Second => second_picks += 1,
                }
            }
        }
        i += 1;
    }
    assert!(first_bans == 7);
    assert!(second_bans == 7);
    assert!(first_picks == CM_TEAM_PICKS);
    assert!(second_picks == CM_TEAM_PICKS);
    assert!(next_ban as usize == CM_BANS_TOTAL);
    assert!(next_pick as usize == 2 * CM_TEAM_PICKS);
};

/// Maps a wire [`CaptainsModePhase`] to Dota 7.42a's `HEROPICK_STATE_CM_*` integer constant.
pub const fn cm_heropick_state(phase: CaptainsModePhase) -> u8 {
    match phase {
        CaptainsModePhase::Intro => 5,
        CaptainsModePhase::CaptainPick => 6,
        CaptainsModePhase::Ban { index, .. } => 7 + index,
        CaptainsModePhase::Pick { index, .. } => 21 + index,
        CaptainsModePhase::HeroAssign => 31,
    }
}

/// Deterministically selects which side gets first pick from a match seed.
pub const fn first_pick_from_seed(seed: u64) -> Team {
    if splitmix64(seed ^ 0x434d_5f46_4952_5354) & 1 == 0 {
        Team::Radiant
    } else {
        Team::Dire
    }
}

/// Timing and side configuration for a [`CaptainsModeDraft`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptainsModeConfig {
    pub first_pick: Team,
    pub intro_ms: u32,
    pub captain_pick_ms: u32,
    pub ban_phase1_ms: u32,
    pub ban_later_ms: u32,
    pub pick_ms: u32,
    pub reserve_ms: u32,
    pub hero_assign_ms: u32,
}

impl CaptainsModeConfig {
    /// Standard Dota 7.42a Captains Mode timers with an explicit first-pick side.
    pub const fn standard(first_pick: Team) -> Self {
        Self {
            first_pick,
            intro_ms: CM_INTRO_MS,
            captain_pick_ms: CM_CAPTAIN_PICK_MS,
            ban_phase1_ms: CM_BAN_PHASE1_MS,
            ban_later_ms: CM_BAN_LATER_MS,
            pick_ms: CM_PICK_MS,
            reserve_ms: CM_RESERVE_MS,
            hero_assign_ms: CM_HERO_ASSIGN_MS,
        }
    }

    /// Standard Dota 7.42a Captains Mode timers with `first_pick` drawn deterministically from `seed`.
    pub const fn from_seed(seed: u64) -> Self {
        Self::standard(first_pick_from_seed(seed))
    }

    const fn step_base_ms(&self, step: DraftStep) -> u32 {
        match step.action {
            DraftAction::Ban(idx) if idx < 7 => self.ban_phase1_ms,
            DraftAction::Ban(_) => self.ban_later_ms,
            DraftAction::Pick(_) => self.pick_ms,
        }
    }
}

/// Why a [`CaptainsModeDraft`] could not be constructed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptainsModeError {
    /// `first_pick` must be [`Team::Radiant`] or [`Team::Dire`].
    InvalidFirstPick(Team),
    /// Captains Mode requires exactly 5 seats per side.
    InvalidTeamSize { team: Team, count: usize },
    /// A slot appeared more than once across the two teams.
    DuplicateSlot(SlotId),
    /// Hero pool has fewer valid unique heroes than the 24 draft turns require.
    PoolTooSmall { available: usize, required: usize },
}

impl fmt::Display for CaptainsModeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CaptainsModeError::InvalidFirstPick(team) => {
                write!(
                    f,
                    "Captains Mode first_pick must be Radiant or Dire, got {team:?}"
                )
            }
            CaptainsModeError::InvalidTeamSize { team, count } => {
                write!(
                    f,
                    "Captains Mode requires {CM_TEAM_PICKS} seats for {team:?}, got {count}"
                )
            }
            CaptainsModeError::DuplicateSlot(slot) => {
                write!(f, "Captains Mode repeated seat slot {}", slot.index())
            }
            CaptainsModeError::PoolTooSmall {
                available,
                required,
            } => {
                write!(
                    f,
                    "Captains Mode requires at least {required} unique heroes in pool, got {available}"
                )
            }
        }
    }
}

impl std::error::Error for CaptainsModeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Intro,
    CaptainPick,
    DraftStep(usize),
    HeroAssign,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SeatAssignment {
    slot: SlotId,
    team: Team,
    hero: Option<HeroId>,
}

/// Pure, deterministic Captains Mode draft state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptainsModeDraft {
    config: CaptainsModeConfig,
    seed: u64,
    pool: Vec<HeroId>,
    seats: [SeatAssignment; 2 * CM_TEAM_PICKS],
    stage: Stage,
    radiant_captain: Option<SlotId>,
    dire_captain: Option<SlotId>,
    bans: Vec<HeroId>,
    radiant_picks: Vec<HeroId>,
    dire_picks: Vec<HeroId>,
    phase_left: GameSpan,
    radiant_reserve: GameSpan,
    dire_reserve: GameSpan,
}

impl CaptainsModeDraft {
    /// Creates a new Captains Mode draft by partitioning `(SlotId, Team)` seats into Radiant and Dire.
    pub fn from_seats(
        config: CaptainsModeConfig,
        seed: u64,
        pool: Vec<HeroId>,
        seats: impl IntoIterator<Item = (SlotId, Team)>,
    ) -> Result<Self, CaptainsModeError> {
        let mut radiant = Vec::with_capacity(CM_TEAM_PICKS);
        let mut dire = Vec::with_capacity(CM_TEAM_PICKS);
        for (slot, team) in seats {
            match team {
                Team::Radiant => radiant.push(slot),
                Team::Dire => dire.push(slot),
                _ => {}
            }
        }
        Self::new(config, seed, pool, &radiant, &dire)
    }

    /// Creates a new Captains Mode draft for 5 Radiant seats and 5 Dire seats.
    pub fn new(
        config: CaptainsModeConfig,
        seed: u64,
        pool: Vec<HeroId>,
        radiant_slots: &[SlotId],
        dire_slots: &[SlotId],
    ) -> Result<Self, CaptainsModeError> {
        if !matches!(config.first_pick, Team::Radiant | Team::Dire) {
            return Err(CaptainsModeError::InvalidFirstPick(config.first_pick));
        }
        if radiant_slots.len() != CM_TEAM_PICKS {
            return Err(CaptainsModeError::InvalidTeamSize {
                team: Team::Radiant,
                count: radiant_slots.len(),
            });
        }
        if dire_slots.len() != CM_TEAM_PICKS {
            return Err(CaptainsModeError::InvalidTeamSize {
                team: Team::Dire,
                count: dire_slots.len(),
            });
        }

        let mut seats = [SeatAssignment {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: None,
        }; 2 * CM_TEAM_PICKS];
        let mut radiant_sorted = [SlotId::of::<0>(); CM_TEAM_PICKS];
        radiant_sorted.copy_from_slice(radiant_slots);
        radiant_sorted.sort_unstable();
        let mut dire_sorted = [SlotId::of::<0>(); CM_TEAM_PICKS];
        dire_sorted.copy_from_slice(dire_slots);
        dire_sorted.sort_unstable();

        let mut written = 0usize;
        for (team, list) in [(Team::Radiant, radiant_sorted), (Team::Dire, dire_sorted)] {
            for slot in list {
                if seats[..written]
                    .iter()
                    .any(|existing| existing.slot == slot)
                {
                    return Err(CaptainsModeError::DuplicateSlot(slot));
                }
                seats[written] = SeatAssignment {
                    slot,
                    team,
                    hero: None,
                };
                written += 1;
            }
        }

        let mut unique_pool = Vec::with_capacity(pool.len());
        for hero in pool {
            if crate::hero_def(hero).is_some() && !unique_pool.contains(&hero) {
                unique_pool.push(hero);
            }
        }
        if unique_pool.len() < CM_DRAFT_STEPS {
            return Err(CaptainsModeError::PoolTooSmall {
                available: unique_pool.len(),
                required: CM_DRAFT_STEPS,
            });
        }

        let (stage, phase_left_ms) = if config.intro_ms > 0 {
            (Stage::Intro, config.intro_ms)
        } else {
            (Stage::CaptainPick, config.captain_pick_ms)
        };

        Ok(Self {
            config,
            seed,
            pool: unique_pool,
            seats,
            stage,
            radiant_captain: None,
            dire_captain: None,
            bans: Vec::with_capacity(CM_BANS_TOTAL),
            radiant_picks: Vec::with_capacity(CM_TEAM_PICKS),
            dire_picks: Vec::with_capacity(CM_TEAM_PICKS),
            phase_left: GameSpan::from_millis(phase_left_ms),
            radiant_reserve: GameSpan::from_millis(config.reserve_ms),
            dire_reserve: GameSpan::from_millis(config.reserve_ms),
        })
    }

    /// Whether every drafted hero has been assigned to a seat and the draft is finished.
    pub const fn is_complete(&self) -> bool {
        matches!(self.stage, Stage::Complete)
    }

    /// Side that acts first in the draft.
    pub const fn first_pick(&self) -> Team {
        self.config.first_pick
    }

    /// Current wire phase, or `None` once complete.
    pub const fn phase(&self) -> Option<CaptainsModePhase> {
        match self.stage {
            Stage::Intro => Some(CaptainsModePhase::Intro),
            Stage::CaptainPick => Some(CaptainsModePhase::CaptainPick),
            Stage::DraftStep(step) => Some(CM_DRAFT_ORDER[step].phase(self.config.first_pick)),
            Stage::HeroAssign => Some(CaptainsModePhase::HeroAssign),
            Stage::Complete => None,
        }
    }

    /// Public snapshot for [`dotaoss_proto::PickPhase::CaptainsMode`], or `None` once complete.
    pub fn state(&self) -> Option<CaptainsModeState> {
        let phase = self.phase()?;
        Some(CaptainsModeState {
            phase,
            first_pick: self.config.first_pick,
            radiant_captain: self.radiant_captain,
            dire_captain: self.dire_captain,
            bans: self.bans.clone(),
            radiant_picks: self.radiant_picks.clone(),
            dire_picks: self.dire_picks.clone(),
            phase_left: self.phase_left,
            radiant_reserve: self.radiant_reserve,
            dire_reserve: self.dire_reserve,
        })
    }

    /// Team that currently owns the active ban or pick turn.
    pub const fn active_team(&self) -> Option<Team> {
        match self.stage {
            Stage::DraftStep(step) => Some(CM_DRAFT_ORDER[step].side.team(self.config.first_pick)),
            _ => None,
        }
    }

    /// Captain seat for `team`, if chosen.
    pub const fn captain(&self, team: Team) -> Option<SlotId> {
        match team {
            Team::Radiant => self.radiant_captain,
            Team::Dire => self.dire_captain,
            _ => None,
        }
    }

    /// Team a seat belongs to, if present in this draft.
    pub fn team_of(&self, slot: SlotId) -> Option<Team> {
        self.seats
            .iter()
            .find(|seat| seat.slot == slot)
            .map(|seat| seat.team)
    }

    /// Heroes banned so far.
    pub fn bans(&self) -> &[HeroId] {
        &self.bans
    }

    /// Heroes drafted into `team`'s pool so far.
    pub fn team_picks(&self, team: Team) -> &[HeroId] {
        match team {
            Team::Radiant => &self.radiant_picks,
            Team::Dire => &self.dire_picks,
            _ => &[],
        }
    }

    /// Whether `hero` has been banned in this draft.
    pub fn is_banned(&self, hero: HeroId) -> bool {
        self.bans.contains(&hero)
    }

    /// Whether `hero` has been drafted into `team`'s pool.
    pub fn is_picked(&self, team: Team, hero: HeroId) -> bool {
        self.team_picks(team).contains(&hero)
    }

    /// Whether `hero` is in the pool and neither banned nor drafted by either side.
    pub fn is_available(&self, hero: HeroId) -> bool {
        self.pool.contains(&hero)
            && !self.bans.contains(&hero)
            && !self.radiant_picks.contains(&hero)
            && !self.dire_picks.contains(&hero)
    }

    /// Hero assigned to `slot` during `HeroAssign` (or after completion).
    pub fn assigned_hero(&self, slot: SlotId) -> Option<HeroId> {
        self.seats
            .iter()
            .find(|seat| seat.slot == slot)
            .and_then(|seat| seat.hero)
    }

    /// Every seat's assignment status.
    pub fn assignments(&self) -> impl Iterator<Item = (SlotId, Team, Option<HeroId>)> + '_ {
        self.seats
            .iter()
            .map(|seat| (seat.slot, seat.team, seat.hero))
    }

    /// Milliseconds until the next automatic timeout transition (`None` once complete).
    pub const fn next_deadline_ms(&self) -> Option<u32> {
        match self.stage {
            Stage::Intro | Stage::CaptainPick | Stage::HeroAssign => Some(self.phase_left.millis()),
            Stage::DraftStep(step) => {
                let reserve = match CM_DRAFT_ORDER[step].side.team(self.config.first_pick) {
                    Team::Radiant => self.radiant_reserve.millis(),
                    _ => self.dire_reserve.millis(),
                };
                Some(self.phase_left.millis().saturating_add(reserve))
            }
            Stage::Complete => None,
        }
    }

    /// Milliseconds until the next clock boundary (`phase_left_ms` reaching 0 or timeout).
    pub const fn next_clock_boundary_ms(&self) -> Option<u32> {
        match self.stage {
            Stage::Intro | Stage::CaptainPick | Stage::HeroAssign => Some(self.phase_left.millis()),
            Stage::DraftStep(step) => {
                if self.phase_left.millis() > 0 {
                    Some(self.phase_left.millis())
                } else {
                    let reserve = match CM_DRAFT_ORDER[step].side.team(self.config.first_pick) {
                        Team::Radiant => self.radiant_reserve.millis(),
                        _ => self.dire_reserve.millis(),
                    };
                    Some(reserve)
                }
            }
            Stage::Complete => None,
        }
    }

    /// Claims `target` as captain on behalf of `sender` during `CaptainPick`.
    ///
    /// Both seats must belong to the same team and that team must not yet have a captain.
    pub fn set_captain(&mut self, sender: SlotId, target: SlotId) -> bool {
        if !matches!(self.stage, Stage::CaptainPick) {
            return false;
        }
        let Some(sender_team) = self.team_of(sender) else {
            return false;
        };
        if self.team_of(target) != Some(sender_team) {
            return false;
        }
        let captain_slot = match sender_team {
            Team::Radiant => &mut self.radiant_captain,
            Team::Dire => &mut self.dire_captain,
            _ => return false,
        };
        if captain_slot.is_some() {
            return false;
        }
        *captain_slot = Some(target);
        if self.radiant_captain.is_some() && self.dire_captain.is_some() {
            self.enter_draft_step(0);
        }
        true
    }

    /// Bans `hero` during the sender's team's active ban turn.
    pub fn ban(&mut self, sender: SlotId, hero: HeroId) -> bool {
        let Stage::DraftStep(step_idx) = self.stage else {
            return false;
        };
        let step = CM_DRAFT_ORDER[step_idx];
        let DraftAction::Ban(_) = step.action else {
            return false;
        };
        let team = step.side.team(self.config.first_pick);
        if self.captain(team) != Some(sender) || !self.is_available(hero) {
            return false;
        }
        debug_assert!(self.bans.len() < CM_BANS_TOTAL);
        self.bans.push(hero);
        self.advance_after_step(step_idx);
        true
    }

    /// Drafts `hero` into the sender's team pool during its active pick turn.
    pub fn pick(&mut self, sender: SlotId, hero: HeroId) -> bool {
        let Stage::DraftStep(step_idx) = self.stage else {
            return false;
        };
        let step = CM_DRAFT_ORDER[step_idx];
        let DraftAction::Pick(_) = step.action else {
            return false;
        };
        let team = step.side.team(self.config.first_pick);
        if self.captain(team) != Some(sender) || !self.is_available(hero) {
            return false;
        }
        self.push_team_pick(team, hero);
        self.advance_after_step(step_idx);
        true
    }

    /// Assigns one of `slot`'s team's 5 drafted heroes during `HeroAssign`.
    pub fn assign_hero(&mut self, slot: SlotId, hero: HeroId) -> bool {
        if !matches!(self.stage, Stage::HeroAssign) {
            return false;
        }
        let Some(index) = self.seats.iter().position(|seat| seat.slot == slot) else {
            return false;
        };
        if self.seats[index].hero.is_some() {
            return false;
        }
        let team = self.seats[index].team;
        if !self.is_picked(team, hero) {
            return false;
        }
        if self
            .seats
            .iter()
            .any(|seat| seat.team == team && seat.hero == Some(hero))
        {
            return false;
        }
        self.seats[index].hero = Some(hero);
        if self.seats.iter().all(|seat| seat.hero.is_some()) {
            self.stage = Stage::Complete;
            self.phase_left = GameSpan::ZERO;
        }
        true
    }

    /// Advances the draft timers by `delta_ms` milliseconds.
    ///
    /// Returns `true` if any phase transition or automatic timeout action occurred.
    pub fn advance(&mut self, delta_ms: u32) -> bool {
        self.advance_by(GameSpan::from_millis(delta_ms))
    }

    /// Spend the base timer before reserve, carrying any unused time into the next phase.
    pub fn advance_by(&mut self, mut elapsed: GameSpan) -> bool {
        fn expired(left: &mut GameSpan, elapsed: &mut GameSpan) -> bool {
            let used = left.millis().min(elapsed.millis());
            *elapsed = GameSpan::from_millis(elapsed.millis() - used);
            *left = GameSpan::from_millis(left.millis() - used);
            *left == GameSpan::ZERO
        }

        let mut transitioned = false;
        while elapsed != GameSpan::ZERO && !self.is_complete() {
            if !expired(&mut self.phase_left, &mut elapsed) {
                break;
            }
            match self.stage {
                Stage::Intro => {
                    self.stage = Stage::CaptainPick;
                    self.phase_left = GameSpan::from_millis(self.config.captain_pick_ms);
                }
                Stage::CaptainPick => {
                    self.auto_assign_captains();
                    self.enter_draft_step(0);
                }
                Stage::DraftStep(step_idx) => {
                    let team = CM_DRAFT_ORDER[step_idx].side.team(self.config.first_pick);
                    let reserve = match team {
                        Team::Radiant => &mut self.radiant_reserve,
                        _ => &mut self.dire_reserve,
                    };
                    if !expired(reserve, &mut elapsed) {
                        break;
                    }
                    self.resolve_step_timeout(step_idx);
                }
                Stage::HeroAssign => {
                    self.auto_assign_remaining_heroes();
                    self.stage = Stage::Complete;
                }
                Stage::Complete => break,
            }
            transitioned = true;
        }
        transitioned
    }

    fn push_team_pick(&mut self, team: Team, hero: HeroId) {
        let picks = match team {
            Team::Radiant => &mut self.radiant_picks,
            _ => &mut self.dire_picks,
        };
        debug_assert!(picks.len() < CM_TEAM_PICKS);
        picks.push(hero);
    }

    fn enter_draft_step(&mut self, step_idx: usize) {
        self.stage = Stage::DraftStep(step_idx);
        self.phase_left = GameSpan::from_millis(self.config.step_base_ms(CM_DRAFT_ORDER[step_idx]));
    }

    fn advance_after_step(&mut self, step_idx: usize) {
        if step_idx + 1 < CM_DRAFT_STEPS {
            self.enter_draft_step(step_idx + 1);
        } else {
            self.stage = Stage::HeroAssign;
            self.phase_left = GameSpan::from_millis(self.config.hero_assign_ms);
        }
    }

    fn auto_assign_captains(&mut self) {
        if self.radiant_captain.is_none() {
            self.radiant_captain = self
                .seats
                .iter()
                .find(|seat| seat.team == Team::Radiant)
                .map(|seat| seat.slot);
        }
        if self.dire_captain.is_none() {
            self.dire_captain = self
                .seats
                .iter()
                .find(|seat| seat.team == Team::Dire)
                .map(|seat| seat.slot);
        }
    }

    fn resolve_step_timeout(&mut self, step_idx: usize) {
        let step = CM_DRAFT_ORDER[step_idx];
        match step.action {
            // Live Dota 7.42a: running out of base + reserve time on a ban turn skips the ban.
            DraftAction::Ban(_) => {}
            // Live Dota 7.42a: running out of base + reserve time on a pick turn auto-picks a
            // random available hero for the active team.
            DraftAction::Pick(_) => {
                let team = step.side.team(self.config.first_pick);
                let hero = self.draw_available_hero(step_idx as u64);
                self.push_team_pick(team, hero);
            }
        }
        self.advance_after_step(step_idx);
    }

    fn draw_available_hero(&self, salt: u64) -> HeroId {
        let available: Vec<HeroId> = self
            .pool
            .iter()
            .copied()
            .filter(|&hero| self.is_available(hero))
            .collect();
        debug_assert!(
            !available.is_empty(),
            "pool was validated to hold at least CM_DRAFT_STEPS unique heroes"
        );
        let draw = splitmix64(self.seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15)) as usize;
        available[draw % available.len()]
    }

    fn auto_assign_remaining_heroes(&mut self) {
        for team in [Team::Radiant, Team::Dire] {
            let remaining: Vec<HeroId> = self
                .team_picks(team)
                .iter()
                .copied()
                .filter(|&hero| {
                    !self
                        .seats
                        .iter()
                        .any(|seat| seat.team == team && seat.hero == Some(hero))
                })
                .collect();
            let mut next = remaining.into_iter();
            for seat in &mut self.seats {
                if seat.team == team && seat.hero.is_none() {
                    seat.hero = next.next();
                }
            }
            debug_assert_eq!(
                next.len(),
                0,
                "drafted team pool must match unassigned seat count"
            );
        }
    }
}

const fn splitmix64(mut state: u64) -> u64 {
    state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    state = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    state = (state ^ (state >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    state ^ (state >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_pool() -> Vec<HeroId> {
        (0..crate::HERO_COUNT as u16).map(HeroId).collect()
    }

    fn rad_slots() -> [SlotId; 5] {
        [
            SlotId::of::<0>(),
            SlotId::of::<1>(),
            SlotId::of::<2>(),
            SlotId::of::<3>(),
            SlotId::of::<4>(),
        ]
    }

    fn dire_slots() -> [SlotId; 5] {
        [
            SlotId::of::<5>(),
            SlotId::of::<6>(),
            SlotId::of::<7>(),
            SlotId::of::<8>(),
            SlotId::of::<9>(),
        ]
    }

    fn make_draft(first_pick: Team, seed: u64) -> CaptainsModeDraft {
        CaptainsModeDraft::new(
            CaptainsModeConfig::standard(first_pick),
            seed,
            full_pool(),
            &rad_slots(),
            &dire_slots(),
        )
        .expect("valid draft")
    }

    #[test]
    fn full_742a_draft_sequence_timers_and_heropick_states_match_live_dota() {
        let mut draft = make_draft(Team::Radiant, 42);
        let init = draft.state().expect("active");
        assert_eq!(init.phase, CaptainsModePhase::CaptainPick);
        assert_eq!(cm_heropick_state(init.phase), 6);
        assert_eq!(init.phase_left, GameSpan::from_millis(10_000));
        assert_eq!(init.radiant_reserve, GameSpan::from_millis(130_000));
        assert_eq!(init.dire_reserve, GameSpan::from_millis(130_000));

        // Cross-team captain claim is rejected; duplicate team claim is rejected.
        assert!(!draft.set_captain(SlotId::of::<0>(), SlotId::of::<5>()));
        assert!(draft.set_captain(SlotId::of::<0>(), SlotId::of::<2>()));
        assert!(!draft.set_captain(SlotId::of::<1>(), SlotId::of::<1>()));
        assert_eq!(draft.phase(), Some(CaptainsModePhase::CaptainPick));
        assert!(draft.set_captain(SlotId::of::<5>(), SlotId::of::<7>()));

        // Verify all 24 steps match exact Dota 7.42a order, timers, and HEROPICK_STATE_CM_*.
        let expected: [(u8, Team, u32, bool); 24] = [
            // Phase 1 Bans: F, F, S, S, F, S, S (20s each)
            (7, Team::Radiant, 20_000, true),
            (8, Team::Radiant, 20_000, true),
            (9, Team::Dire, 20_000, true),
            (10, Team::Dire, 20_000, true),
            (11, Team::Radiant, 20_000, true),
            (12, Team::Dire, 20_000, true),
            (13, Team::Dire, 20_000, true),
            // Phase 1 Picks: F, S (30s each)
            (21, Team::Radiant, 30_000, false),
            (22, Team::Dire, 30_000, false),
            // Phase 2 Bans: F, F, S (30s each)
            (14, Team::Radiant, 30_000, true),
            (15, Team::Radiant, 30_000, true),
            (16, Team::Dire, 30_000, true),
            // Phase 2 Picks: S, F, F, S, S, F (30s each)
            (23, Team::Dire, 30_000, false),
            (24, Team::Radiant, 30_000, false),
            (25, Team::Radiant, 30_000, false),
            (26, Team::Dire, 30_000, false),
            (27, Team::Dire, 30_000, false),
            (28, Team::Radiant, 30_000, false),
            // Phase 3 Bans: F, S, F, S (30s each)
            (17, Team::Radiant, 30_000, true),
            (18, Team::Dire, 30_000, true),
            (19, Team::Radiant, 30_000, true),
            (20, Team::Dire, 30_000, true),
            // Phase 3 Picks: F, S (30s each)
            (29, Team::Radiant, 30_000, false),
            (30, Team::Dire, 30_000, false),
        ];

        for (step_idx, &(expected_code, expected_team, expected_ms, is_ban)) in
            expected.iter().enumerate()
        {
            let state = draft.state().expect("in draft");
            assert_eq!(
                cm_heropick_state(state.phase),
                expected_code,
                "step {step_idx}"
            );
            assert_eq!(draft.active_team(), Some(expected_team), "step {step_idx}");
            assert_eq!(
                state.phase_left,
                GameSpan::from_millis(expected_ms),
                "step {step_idx}"
            );

            let hero = HeroId(step_idx as u16);
            let captain = if expected_team == Team::Radiant {
                SlotId::of::<2>()
            } else {
                SlotId::of::<7>()
            };
            let non_captain = if expected_team == Team::Radiant {
                SlotId::of::<0>()
            } else {
                SlotId::of::<5>()
            };
            let enemy_captain = if expected_team == Team::Radiant {
                SlotId::of::<7>()
            } else {
                SlotId::of::<2>()
            };

            if is_ban {
                assert!(!draft.ban(non_captain, hero));
                assert!(!draft.ban(enemy_captain, hero));
                assert!(!draft.pick(captain, hero));
                assert!(draft.ban(captain, hero));
                assert!(draft.is_banned(hero));
            } else {
                assert!(!draft.pick(non_captain, hero));
                assert!(!draft.pick(enemy_captain, hero));
                assert!(!draft.ban(captain, hero));
                assert!(draft.pick(captain, hero));
                assert!(draft.is_picked(expected_team, hero));
            }
        }

        let assign_state = draft.state().expect("hero assign");
        assert_eq!(assign_state.phase, CaptainsModePhase::HeroAssign);
        assert_eq!(cm_heropick_state(assign_state.phase), 31);
        assert_eq!(assign_state.phase_left, GameSpan::from_millis(60_000));
        assert_eq!(assign_state.bans.len(), 14);
        assert_eq!(assign_state.radiant_picks.len(), 5);
        assert_eq!(assign_state.dire_picks.len(), 5);

        // Undrafted, banned, and enemy-drafted heroes must be rejected during HeroAssign.
        assert!(!draft.assign_hero(SlotId::of::<0>(), HeroId(0))); // banned
        assert!(!draft.assign_hero(SlotId::of::<0>(), HeroId(50))); // undrafted
        assert!(!draft.assign_hero(SlotId::of::<0>(), assign_state.dire_picks[0])); // enemy hero

        let rad_picks = assign_state.radiant_picks.clone();
        let dire_picks = assign_state.dire_picks.clone();
        assert!(draft.assign_hero(SlotId::of::<0>(), rad_picks[0]));
        // Duplicate assignment to a second seat or reassigning an already-assigned seat is rejected.
        assert!(!draft.assign_hero(SlotId::of::<1>(), rad_picks[0]));
        assert!(!draft.assign_hero(SlotId::of::<0>(), rad_picks[1]));

        for (i, &hero) in rad_picks.iter().enumerate().skip(1) {
            assert!(draft.assign_hero(SlotId::new(i as u8).expect("slot"), hero));
        }
        for (i, &hero) in dire_picks.iter().enumerate() {
            assert!(draft.assign_hero(SlotId::new(5 + i as u8).expect("slot"), hero));
        }
        assert!(draft.is_complete());
        assert!(draft.state().is_none());
    }

    #[test]
    fn dire_first_pick_mirrors_all_24_turns() {
        let mut draft = make_draft(Team::Dire, 99);
        assert!(draft.set_captain(SlotId::of::<0>(), SlotId::of::<0>()));
        assert!(draft.set_captain(SlotId::of::<5>(), SlotId::of::<5>()));

        // Phase 1 bans: Dire, Dire, Radiant, Radiant, Dire, Radiant, Radiant
        let expected_p1 = [
            Team::Dire,
            Team::Dire,
            Team::Radiant,
            Team::Radiant,
            Team::Dire,
            Team::Radiant,
            Team::Radiant,
        ];
        for (i, &team) in expected_p1.iter().enumerate() {
            assert_eq!(draft.active_team(), Some(team));
            let cap = draft.captain(team).unwrap();
            assert!(draft.ban(cap, HeroId(i as u16)));
        }
        // SELECT1 is Dire, SELECT2 is Radiant.
        assert_eq!(draft.active_team(), Some(Team::Dire));
        assert!(draft.pick(SlotId::of::<5>(), HeroId(10)));
        assert_eq!(draft.active_team(), Some(Team::Radiant));
        assert!(draft.pick(SlotId::of::<0>(), HeroId(11)));
    }

    #[test]
    fn reserve_rollover_timeout_skips_ban_and_auto_picks_hero() {
        let mut draft = make_draft(Team::Radiant, 7);

        // CaptainPick timeout auto-assigns first seats (0 and 5) and enters BAN1.
        assert!(!draft.advance(5_000));
        assert_eq!(
            draft.state().unwrap().phase_left,
            GameSpan::from_millis(5_000)
        );
        assert!(draft.advance(5_000));
        assert_eq!(draft.captain(Team::Radiant), Some(SlotId::of::<0>()));
        assert_eq!(draft.captain(Team::Dire), Some(SlotId::of::<5>()));
        assert_eq!(
            draft.phase(),
            Some(CaptainsModePhase::Ban {
                index: 0,
                team: Team::Radiant
            })
        );

        // Drain BAN1 base time (20s): enters reserve without timing out.
        assert!(!draft.advance(20_000));
        let mid = draft.state().unwrap();
        assert_eq!(mid.phase_left, GameSpan::ZERO);
        assert_eq!(mid.radiant_reserve, GameSpan::from_millis(130_000));

        // Drain 100s of Radiant reserve -> still in BAN1 with 30s reserve left.
        assert!(!draft.advance(100_000));
        assert_eq!(
            draft.state().unwrap().radiant_reserve,
            GameSpan::from_millis(30_000)
        );

        // Drain final 30s of Radiant reserve -> skips BAN1, enters BAN2 (Radiant, 20s base, 0 reserve).
        assert!(draft.advance(30_000));
        let ban2 = draft.state().unwrap();
        assert_eq!(
            ban2.phase,
            CaptainsModePhase::Ban {
                index: 1,
                team: Team::Radiant
            }
        );
        assert_eq!(ban2.bans.len(), 0);
        assert_eq!(ban2.phase_left, GameSpan::from_millis(20_000));
        assert_eq!(ban2.radiant_reserve, GameSpan::ZERO);
        assert_eq!(ban2.dire_reserve, GameSpan::from_millis(130_000));

        // BAN2 with 0 reserve times out after exactly 20s and skips ban.
        assert!(draft.advance(20_000));
        assert_eq!(
            draft.phase(),
            Some(CaptainsModePhase::Ban {
                index: 2,
                team: Team::Dire
            })
        );
        assert_eq!(draft.bans().len(), 0);

        // Fast-forward BAN3..BAN7 by active bans, then let Radiant time out SELECT1 (30s, 0 reserve).
        for i in 2..7 {
            let team = draft.active_team().unwrap();
            let cap = draft.captain(team).unwrap();
            assert!(draft.ban(cap, HeroId(i as u16)));
        }
        assert_eq!(
            draft.phase(),
            Some(CaptainsModePhase::Pick {
                index: 0,
                team: Team::Radiant
            })
        );
        assert!(draft.advance(30_000));
        assert_eq!(
            draft.phase(),
            Some(CaptainsModePhase::Pick {
                index: 1,
                team: Team::Dire
            })
        );
        assert_eq!(draft.team_picks(Team::Radiant).len(), 1);
        let auto_hero = draft.team_picks(Team::Radiant)[0];
        assert!(!draft.is_banned(auto_hero));
    }

    #[test]
    fn duplicate_ban_and_picking_banned_or_picked_hero_are_rejected() {
        let mut draft = make_draft(Team::Radiant, 11);
        assert!(draft.set_captain(SlotId::of::<0>(), SlotId::of::<0>()));
        assert!(draft.set_captain(SlotId::of::<5>(), SlotId::of::<5>()));

        assert!(draft.ban(SlotId::of::<0>(), HeroId(3)));
        // Already banned
        assert!(!draft.ban(SlotId::of::<0>(), HeroId(3)));
        // Unknown hero id
        assert!(!draft.ban(SlotId::of::<0>(), HeroId(9999)));

        // Finish Phase 1 bans
        for h in 4..10 {
            let cap = draft.captain(draft.active_team().unwrap()).unwrap();
            assert!(draft.ban(cap, HeroId(h)));
        }

        // Cannot pick a banned hero
        assert!(!draft.pick(SlotId::of::<0>(), HeroId(3)));
        assert!(draft.pick(SlotId::of::<0>(), HeroId(20)));
        // Dire cannot pick Radiant's picked hero
        assert!(!draft.pick(SlotId::of::<5>(), HeroId(20)));
    }

    #[test]
    fn full_timeout_draft_is_deterministic_and_assigns_ten_unique_heroes() {
        let run = |seed| {
            let mut draft = CaptainsModeDraft::new(
                CaptainsModeConfig::from_seed(seed),
                seed,
                full_pool(),
                &rad_slots(),
                &dire_slots(),
            )
            .unwrap();
            while !draft.is_complete() {
                let due = draft.next_deadline_ms().unwrap().max(1);
                draft.advance(due);
            }
            let assigned: Vec<(SlotId, Team, HeroId)> = draft
                .assignments()
                .map(|(s, t, h)| (s, t, h.expect("all assigned")))
                .collect();
            (draft.first_pick(), assigned)
        };

        let (fp_a, a) = run(12345);
        let (fp_b, b) = run(12345);
        assert_eq!(fp_a, fp_b);
        assert_eq!(a, b);
        assert_eq!(a.len(), 10);
        let mut unique: Vec<HeroId> = a.iter().map(|&(_, _, h)| h).collect();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 10, "all 10 assigned heroes must be unique");
    }

    #[test]
    fn intro_phase_transitions_into_captain_pick_when_configured() {
        let mut cfg = CaptainsModeConfig::standard(Team::Radiant);
        cfg.intro_ms = 5_000;
        let mut draft =
            CaptainsModeDraft::new(cfg, 1, full_pool(), &rad_slots(), &dire_slots()).unwrap();
        assert_eq!(draft.phase(), Some(CaptainsModePhase::Intro));
        assert_eq!(cm_heropick_state(CaptainsModePhase::Intro), 5);
        assert!(!draft.set_captain(SlotId::of::<0>(), SlotId::of::<0>()));
        assert!(!draft.advance(3_000));
        assert_eq!(
            draft.state().unwrap().phase_left,
            GameSpan::from_millis(2_000)
        );
        assert!(draft.advance(2_000));
        assert_eq!(draft.phase(), Some(CaptainsModePhase::CaptainPick));
        assert_eq!(
            draft.state().unwrap().phase_left,
            GameSpan::from_millis(CM_CAPTAIN_PICK_MS)
        );
    }

    #[test]
    fn hero_assign_partial_manual_plus_timeout_preserves_manual_and_fills_rest() {
        let mut draft = make_draft(Team::Radiant, 55);
        assert!(draft.set_captain(SlotId::of::<0>(), SlotId::of::<0>()));
        assert!(draft.set_captain(SlotId::of::<5>(), SlotId::of::<5>()));
        for (i, step) in CM_DRAFT_ORDER.iter().enumerate() {
            let cap = draft.captain(draft.active_team().unwrap()).unwrap();
            let hero = HeroId(i as u16);
            match step.action {
                DraftAction::Ban(_) => assert!(draft.ban(cap, hero)),
                DraftAction::Pick(_) => assert!(draft.pick(cap, hero)),
            }
        }
        let state = draft.state().unwrap();
        assert_eq!(state.phase, CaptainsModePhase::HeroAssign);
        // Seat 2 takes Radiant's 5th drafted hero; seat 7 takes Dire's 3rd drafted hero.
        let r_chosen = state.radiant_picks[4];
        let d_chosen = state.dire_picks[2];
        assert!(draft.assign_hero(SlotId::of::<2>(), r_chosen));
        assert!(draft.assign_hero(SlotId::of::<7>(), d_chosen));
        assert!(!draft.is_complete());

        assert!(draft.advance(CM_HERO_ASSIGN_MS));
        assert!(draft.is_complete());
        assert_eq!(draft.assigned_hero(SlotId::of::<2>()), Some(r_chosen));
        assert_eq!(draft.assigned_hero(SlotId::of::<7>()), Some(d_chosen));
        for slot in rad_slots() {
            let h = draft.assigned_hero(slot).unwrap();
            assert!(state.radiant_picks.contains(&h));
        }
        for slot in dire_slots() {
            let h = draft.assigned_hero(slot).unwrap();
            assert!(state.dire_picks.contains(&h));
        }
    }
}
