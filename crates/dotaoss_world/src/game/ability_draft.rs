//! Dota 7.42 Ability Draft snake-draft engine and runtime kit wiring.

use core::fmt;

use dotaoss_core::{
    HEROES, ability_def, draft_bundle, draftable_kit, hero_def, hero_talent_keys, is_hero_innate,
    is_linked_sub_ability, map_of, reduced_draft_pool, rules, scepter_granted_ability,
    shard_granted_ability,
};
use dotaoss_proto::AbilityDraftSnapshot;
use dotaoss_proto::{
    AD_BASIC_QUOTA, AD_DRAFT_ROUNDS, AbilityDraftPool, AbilityId, DraftAbilitySlot, DraftChoice,
    DraftHeroSlot, DraftPickEvent, DraftedKit, HeroId, MAX_AD_KIT_ABILITIES, MAX_SEATS, Pick,
    SeatDraftState, SlotId, Team,
};

use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;

use crate::engine::{Entity, Fnv, StateHash};
use crate::game::{
    AbilityBook, AbilityState, MatchConfig, MatchConfigError, MatchRng, Seat, World,
};

/// Default ticks per turn in Ability Draft (`7s` at `30 Hz`).
pub const DEFAULT_AD_PICK_TIMEOUT_TICKS: u32 =
    rules::ABILITY_DRAFT_TURN_SECS as u32 * rules::TICKS_PER_SECOND;

/// Default extra hero bodies added to the shared Ability Draft pool beyond the seated players.
pub const DEFAULT_AD_EXTRA_HEROES: u8 = 2;

/// Configuration for an [`AbilityDraftSession`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityDraftConfig {
    /// Expected number of player seats (`1..=10`).
    pub seat_count: u8,
    /// Whether Radiant takes the first pick of Round 1 (alternating teams in base turn order).
    pub radiant_first: bool,
    /// Ticks before an active draft turn automatically picks a valid remaining option.
    pub pick_timeout_ticks: u32,
    /// Number of extra unpicked hero bodies added to the pool (`2` in standard Dota 7.42 AD).
    pub extra_heroes: u8,
}

impl Default for AbilityDraftConfig {
    fn default() -> Self {
        Self {
            seat_count: 10,
            radiant_first: true,
            pick_timeout_ticks: DEFAULT_AD_PICK_TIMEOUT_TICKS,
            extra_heroes: DEFAULT_AD_EXTRA_HEROES,
        }
    }
}

/// Why an [`AbilityDraftSession`] could not be created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityDraftError {
    /// No seats were supplied.
    EmptySeats,
    /// More seats than `MAX_SEATS` (`10`), or `seat_count` mismatch.
    TooManySeats { count: usize },
    /// `cfg.seat_count` did not match `seats.len()`.
    SeatCountMismatch { expected: u8, got: usize },
    /// Two seats shared the same [`SlotId`].
    DuplicateSeat { slot: SlotId },
    /// A seat carried a non-player team (`Team::Neutral`).
    InvalidTeam { slot: SlotId, team: Team },
    /// `pick_timeout_ticks` was zero.
    ZeroTimeout,
    /// The pool drawn holds no body and abilities within the slot budget for every seat.
    NoLegalCompletion,
}

impl fmt::Display for AbilityDraftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySeats => f.write_str("ability draft requires at least one seat"),
            Self::TooManySeats { count } => {
                write!(
                    f,
                    "ability draft supports at most {MAX_SEATS} seats, got {count}"
                )
            }
            Self::SeatCountMismatch { expected, got } => write!(
                f,
                "ability draft config seat_count {expected} does not match {got} seats"
            ),
            Self::DuplicateSeat { slot } => {
                write!(f, "duplicate seat slot {} in ability draft", slot.index())
            }
            Self::InvalidTeam { slot, team } => {
                write!(
                    f,
                    "seat {} has invalid team {team:?} for ability draft",
                    slot.index()
                )
            }
            Self::ZeroTimeout => f.write_str("ability draft pick_timeout_ticks must be > 0"),
            Self::NoLegalCompletion => {
                f.write_str("the ability draft pool leaves a seat without a legal kit")
            }
        }
    }
}

impl std::error::Error for AbilityDraftError {}

/// Why a draft action (`submit_pick` or `finish`) was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftError {
    /// All 5 rounds of picks have already completed.
    DraftComplete,
    /// `finish()` was called before all turns completed.
    DraftIncomplete {
        completed_turns: usize,
        total_turns: usize,
    },
    /// `slot` does not belong to any seat in the session.
    UnknownSeat { slot: SlotId },
    /// `slot` tried to pick on another seat's turn.
    OutOfTurn { expected: SlotId, got: SlotId },
    /// The requested hero is not in this session's 12-hero pool.
    HeroNotInPool { hero: HeroId },
    /// The requested hero was already drafted by `by`.
    HeroAlreadyTaken { hero: HeroId, by: SlotId },
    /// The requested ability is not in this session's 48-ability pool.
    AbilityNotInPool { ability: AbilityId },
    /// The requested ability was already drafted by `by`.
    AbilityAlreadyTaken { ability: AbilityId, by: SlotId },
    /// The seat has already drafted its 1 hero body.
    HeroQuotaFull { slot: SlotId },
    /// The seat has already drafted its 3 basic abilities.
    BasicQuotaFull { slot: SlotId },
    /// The seat has already drafted its 1 ultimate ability.
    UltimateQuotaFull { slot: SlotId },
    /// The pick would overflow the projected active ability bar.
    AbilitySlotBudget { slot: SlotId },
}

impl fmt::Display for DraftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DraftComplete => f.write_str("ability draft is already complete"),
            Self::DraftIncomplete {
                completed_turns,
                total_turns,
            } => write!(
                f,
                "ability draft is incomplete ({completed_turns}/{total_turns} turns)"
            ),
            Self::UnknownSeat { slot } => write!(f, "unknown seat slot {}", slot.index()),
            Self::OutOfTurn { expected, got } => write!(
                f,
                "seat {} cannot pick on seat {}'s turn",
                got.index(),
                expected.index()
            ),
            Self::HeroNotInPool { hero } => {
                write!(f, "hero {} is not in the ability draft pool", hero.0)
            }
            Self::HeroAlreadyTaken { hero, by } => {
                write!(
                    f,
                    "hero {} was already drafted by seat {}",
                    hero.0,
                    by.index()
                )
            }
            Self::AbilityNotInPool { ability } => {
                write!(f, "ability {} is not in the ability draft pool", ability.0)
            }
            Self::AbilityAlreadyTaken { ability, by } => write!(
                f,
                "ability {} was already drafted by seat {}",
                ability.0,
                by.index()
            ),
            Self::HeroQuotaFull { slot } => {
                write!(f, "seat {} already drafted a hero body", slot.index())
            }
            Self::BasicQuotaFull { slot } => {
                write!(f, "seat {} already drafted 3 basic abilities", slot.index())
            }
            Self::UltimateQuotaFull { slot } => {
                write!(
                    f,
                    "seat {} already drafted an ultimate ability",
                    slot.index()
                )
            }
            Self::AbilitySlotBudget { slot } => write!(
                f,
                "seat {}'s pick leaves no completion within {MAX_ABILITY_SLOTS} active ability slots",
                slot.index()
            ),
        }
    }
}

impl std::error::Error for DraftError {}

/// Why a [`DraftedKit`] slice passed to [`World::new_ability_draft`] was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftKitError {
    /// Number of kits did not match `cfg.picks.len()`.
    KitCountMismatch { expected: usize, got: usize },
    /// A kit referenced a [`SlotId`] not present in `cfg.picks`.
    UnknownSeat { slot: SlotId },
    /// Two kits referenced the same [`SlotId`].
    DuplicateSeat { slot: SlotId },
    /// A kit carried 0 abilities.
    EmptyKit { slot: SlotId },
    /// A kit carried more than [`MAX_AD_KIT_ABILITIES`] (`12`) abilities.
    TooManyAbilities { slot: SlotId, count: usize },
    /// A kit contained an unknown or non-hero [`AbilityId`].
    InvalidAbility { slot: SlotId, ability: AbilityId },
    /// A kit contained the same [`AbilityId`] more than once.
    DuplicateAbility { slot: SlotId, ability: AbilityId },
    /// The expanded kit exceeds the projected active ability bar.
    AbilitySlotBudget { slot: SlotId, count: usize },
}

impl fmt::Display for DraftKitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KitCountMismatch { expected, got } => write!(
                f,
                "ability draft expected {expected} drafted kits (one per pick), got {got}"
            ),
            Self::UnknownSeat { slot } => {
                write!(
                    f,
                    "drafted kit references unknown seat slot {}",
                    slot.index()
                )
            }
            Self::DuplicateSeat { slot } => {
                write!(f, "duplicate drafted kit for seat slot {}", slot.index())
            }
            Self::EmptyKit { slot } => {
                write!(f, "drafted kit for seat {} cannot be empty", slot.index())
            }
            Self::TooManyAbilities { slot, count } => write!(
                f,
                "drafted kit for seat {} has {count} abilities (max {MAX_AD_KIT_ABILITIES})",
                slot.index()
            ),
            Self::AbilitySlotBudget { slot, count } => write!(
                f,
                "drafted kit for seat {} has {count} active ability slots (max {MAX_ABILITY_SLOTS})",
                slot.index()
            ),
            Self::InvalidAbility { slot, ability } => write!(
                f,
                "drafted kit for seat {} contains invalid ability {}",
                slot.index(),
                ability.0
            ),
            Self::DuplicateAbility { slot, ability } => write!(
                f,
                "drafted kit for seat {} contains duplicate ability {}",
                slot.index(),
                ability.0
            ),
        }
    }
}

impl std::error::Error for DraftKitError {}

/// Deterministic Dota 7.42 Ability Draft snake-draft state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityDraftSession {
    cfg: AbilityDraftConfig,
    pool: AbilityDraftPool,
    seats: Vec<SeatDraftState>,
    /// A full legal allocation of the choices available to each seat.
    completion: Vec<SeatDraftState>,
    base_order: Vec<SlotId>,
    turn_cursor: usize,
    ticks_remaining: u32,
    auto_pick_step: u16,
}

impl AbilityDraftSession {
    /// Creates a new Ability Draft session, drawing distinct hero bodies and their draftable
    /// abilities deterministically from `rng`, within the protocol pool limits.
    pub fn new(
        rng: &mut MatchRng,
        seats: &[(SlotId, Team)],
        cfg: AbilityDraftConfig,
    ) -> Result<Self, AbilityDraftError> {
        if seats.is_empty() {
            return Err(AbilityDraftError::EmptySeats);
        }
        if seats.len() > MAX_SEATS {
            return Err(AbilityDraftError::TooManySeats { count: seats.len() });
        }
        if cfg.seat_count != 0 && usize::from(cfg.seat_count) != seats.len() {
            return Err(AbilityDraftError::SeatCountMismatch {
                expected: cfg.seat_count,
                got: seats.len(),
            });
        }
        if cfg.pick_timeout_ticks == 0 {
            return Err(AbilityDraftError::ZeroTimeout);
        }
        for (i, &(slot, team)) in seats.iter().enumerate() {
            if !matches!(team, Team::Radiant | Team::Dire) {
                return Err(AbilityDraftError::InvalidTeam { slot, team });
            }
            if seats[..i].iter().any(|&(other, _)| other == slot) {
                return Err(AbilityDraftError::DuplicateSeat { slot });
            }
        }

        // Deterministically shuffle all registered heroes using Fisher-Yates on a dedicated stream.
        let mut deck: Vec<HeroId> = HEROES.iter().map(|h| h.id).collect();
        let mut stream = rng.for_ability_draft(0);
        for i in (1..deck.len()).rev() {
            let j = stream.below((i + 1) as u32) as usize;
            deck.swap(i, j);
        }

        let (heroes, abilities) = draft_pool(&deck, seats.len(), cfg.extra_heroes);

        let mut sorted_seats = seats.to_vec();
        sorted_seats.sort_by_key(|&(slot, _)| slot.index());
        let base_order = draft_turn_order(&sorted_seats, cfg.radiant_first);

        let seat_states: Vec<_> = sorted_seats
            .into_iter()
            .map(|(slot, team)| SeatDraftState {
                slot,
                team,
                hero: None,
                basics: Vec::with_capacity(usize::from(AD_BASIC_QUOTA)),
                ultimate: None,
            })
            .collect();

        let completion = initial_completion(&seat_states, &heroes, &abilities)
            .ok_or(AbilityDraftError::NoLegalCompletion)?;
        Ok(Self {
            cfg: AbilityDraftConfig {
                seat_count: seats.len() as u8,
                ..cfg
            },
            pool: AbilityDraftPool { heroes, abilities },
            seats: seat_states,
            completion,
            base_order,
            turn_cursor: 0,
            ticks_remaining: cfg.pick_timeout_ticks,
            auto_pick_step: 1,
        })
    }

    /// The shared hero and ability draft pool.
    #[must_use]
    pub fn pool(&self) -> &AbilityDraftPool {
        &self.pool
    }

    /// Total number of turns across all 5 snake rounds (`5 * seats.len()`).
    #[must_use]
    pub fn total_turns(&self) -> usize {
        usize::from(AD_DRAFT_ROUNDS) * self.base_order.len()
    }

    /// Whether all 5 rounds of picks have finished.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.turn_cursor >= self.total_turns()
    }

    /// Zero-based round index (`0..5`, or `5` when completed).
    #[must_use]
    pub fn current_round(&self) -> u8 {
        if self.is_complete() {
            AD_DRAFT_ROUNDS
        } else {
            (self.turn_cursor / self.base_order.len()) as u8
        }
    }

    /// Zero-based turn index within the overall draft (`0..total_turns()`).
    #[must_use]
    pub fn current_turn(&self) -> u8 {
        self.turn_cursor as u8
    }

    /// Remaining ticks on the active turn before auto-pick triggers.
    #[must_use]
    pub fn ticks_remaining(&self) -> u32 {
        if self.is_complete() {
            0
        } else {
            self.ticks_remaining
        }
    }

    /// Returns the [`SlotId`] whose turn it is at `turn_index` (`0..total_turns()`) under
    /// 5-round snake-draft ordering (even rounds forward, odd rounds reversed).
    #[must_use]
    pub fn slot_for_turn(&self, turn_index: usize) -> Option<SlotId> {
        let n = self.base_order.len();
        if n == 0 || turn_index >= self.total_turns() {
            return None;
        }
        let round = turn_index / n;
        let offset = turn_index % n;
        let reversed = round % 2 == 1;
        let idx = if reversed { n - 1 - offset } else { offset };
        Some(self.base_order[idx])
    }

    /// Returns the [`SlotId`] currently on the clock, or `None` once the draft is complete.
    #[must_use]
    pub fn active_slot(&self) -> Option<SlotId> {
        self.slot_for_turn(self.turn_cursor)
    }

    /// Produces a serializable wire snapshot of the draft session.
    #[must_use]
    pub fn snapshot(&self) -> AbilityDraftSnapshot {
        AbilityDraftSnapshot {
            pool: self.pool.clone(),
            seats: self.seats.clone(),
            round: self.current_round(),
            turn: self.current_turn(),
            active_slot: self.active_slot(),
            left: dotaoss_proto::TickRate::DOTA
                .span(dotaoss_proto::Ticks::new(self.ticks_remaining()))
                .unwrap_or(dotaoss_proto::GameSpan::from_millis(u32::MAX)),
        }
    }

    /// Submits an explicit pick for `slot` on its turn.
    pub fn submit_pick(
        &mut self,
        slot: SlotId,
        choice: DraftChoice,
    ) -> Result<DraftPickEvent, DraftError> {
        self.apply_pick(slot, choice, false)
    }

    fn apply_pick(
        &mut self,
        slot: SlotId,
        choice: DraftChoice,
        auto_picked: bool,
    ) -> Result<DraftPickEvent, DraftError> {
        if self.is_complete() {
            return Err(DraftError::DraftComplete);
        }
        if !self.seats.iter().any(|s| s.slot == slot) {
            return Err(DraftError::UnknownSeat { slot });
        }
        let expected = self.active_slot().ok_or(DraftError::DraftComplete)?;
        if slot != expected {
            return Err(DraftError::OutOfTurn {
                expected,
                got: slot,
            });
        }
        let seat_idx = self
            .seats
            .iter()
            .position(|s| s.slot == slot)
            .ok_or(DraftError::UnknownSeat { slot })?;

        match choice {
            DraftChoice::Hero(hero) => {
                let hero_idx = self
                    .pool
                    .heroes
                    .iter()
                    .position(|h| h.hero == hero)
                    .ok_or(DraftError::HeroNotInPool { hero })?;
                if let Some(by) = self.pool.heroes[hero_idx].taken_by {
                    return Err(DraftError::HeroAlreadyTaken { hero, by });
                }
                if self.seats[seat_idx].hero.is_some() {
                    return Err(DraftError::HeroQuotaFull { slot });
                }
                self.reserve_slot_budget(seat_idx, choice, false)?;
                self.pool.heroes[hero_idx].taken_by = Some(slot);
                self.seats[seat_idx].hero = Some(hero);
            }
            DraftChoice::Ability(ability) => {
                let ab_idx = self
                    .pool
                    .abilities
                    .iter()
                    .position(|a| a.ability == ability)
                    .ok_or(DraftError::AbilityNotInPool { ability })?;
                if let Some(by) = self.pool.abilities[ab_idx].taken_by {
                    return Err(DraftError::AbilityAlreadyTaken { ability, by });
                }
                let is_ult = self.pool.abilities[ab_idx].is_ultimate;
                if is_ult {
                    if self.seats[seat_idx].ultimate.is_some() {
                        return Err(DraftError::UltimateQuotaFull { slot });
                    }
                    self.reserve_slot_budget(seat_idx, choice, true)?;
                    self.pool.abilities[ab_idx].taken_by = Some(slot);
                    self.seats[seat_idx].ultimate = Some(ability);
                } else {
                    if self.seats[seat_idx].basics.len() >= usize::from(AD_BASIC_QUOTA) {
                        return Err(DraftError::BasicQuotaFull { slot });
                    }
                    self.reserve_slot_budget(seat_idx, choice, false)?;
                    self.pool.abilities[ab_idx].taken_by = Some(slot);
                    self.seats[seat_idx].basics.push(ability);
                }
            }
        }

        let event = DraftPickEvent {
            round: self.current_round(),
            turn: self.current_turn(),
            slot,
            choice,
            auto_picked,
        };
        self.pass_turn();
        Ok(event)
    }

    fn pass_turn(&mut self) {
        self.turn_cursor += 1;
        self.ticks_remaining = if self.is_complete() {
            0
        } else {
            self.cfg.pick_timeout_ticks
        };
    }

    fn reserve_slot_budget(
        &mut self,
        seat: usize,
        choice: DraftChoice,
        ultimate: bool,
    ) -> Result<(), DraftError> {
        if has_draft_pick(&self.completion[seat], choice) {
            return Ok(());
        }
        let Some(completion) = self.plan_completion(seat, choice, ultimate) else {
            return Err(DraftError::AbilitySlotBudget {
                slot: self.seats[seat].slot,
            });
        };
        self.completion = completion;
        Ok(())
    }

    fn plan_completion(
        &self,
        seat: usize,
        choice: DraftChoice,
        ultimate: bool,
    ) -> Option<Vec<SeatDraftState>> {
        let mut plan = self.seats.clone();
        assign_draft_pick(&mut plan[seat], choice, ultimate);
        if draft_slot_count(&plan[seat]) > MAX_ABILITY_SLOTS {
            return None;
        }
        let mut heroes: Vec<_> = self
            .pool
            .heroes
            .iter()
            .filter_map(|entry| {
                (entry.taken_by.is_none() && choice != DraftChoice::Hero(entry.hero))
                    .then_some(entry.hero)
            })
            .collect();
        let available = |ultimate| {
            self.pool
                .abilities
                .iter()
                .filter_map(|entry| {
                    (entry.is_ultimate == ultimate
                        && entry.taken_by.is_none()
                        && choice != DraftChoice::Ability(entry.ability))
                    .then_some(entry.ability)
                })
                .collect::<Vec<_>>()
        };
        let mut ultimates = available(true);
        let mut basics = available(false);
        let mut order: Vec<_> = (0..plan.len()).collect();

        // Seats closest to the limit get the first choice of inexpensive spells and bodies.
        order.sort_by_key(|&at| std::cmp::Reverse(draft_slot_count(&plan[at])));
        for at in order {
            let seat = &mut plan[at];
            if seat.hero.is_none() {
                let abilities = draft_abilities(seat);
                let pick = heroes
                    .iter()
                    .copied()
                    .enumerate()
                    .min_by_key(|&(_, hero)| active_slot_count(Some(hero), &abilities))?
                    .0;
                seat.hero = Some(heroes.remove(pick));
            }
            if seat.ultimate.is_none() {
                fill_draft_ability(seat, &mut ultimates, true)?;
            }
            for _ in seat.basics.len()..usize::from(AD_BASIC_QUOTA) {
                fill_draft_ability(seat, &mut basics, false)?;
            }
            if draft_slot_count(seat) > MAX_ABILITY_SLOTS {
                return None;
            }
        }
        Some(plan)
    }

    /// Deterministically picks a random valid remaining option for the active seat on turn timeout,
    /// respecting the seat's unfilled quotas (`1` hero body, `3` basics, `1` ultimate).
    ///
    /// Nothing once the draft is complete. The completion every pick reserves leaves the active
    /// seat an option; were there none, its turn would pass with nothing picked, so that the draft
    /// still ends and [`Self::finish`] tells what it lacks.
    pub fn auto_pick_current(&mut self, rng: &mut MatchRng) -> Option<DraftPickEvent> {
        let slot = self.active_slot()?;
        let picked = self.auto_pick_for(slot, rng);
        if picked.is_none() {
            self.pass_turn();
        }
        picked
    }

    fn auto_pick_for(&mut self, slot: SlotId, rng: &mut MatchRng) -> Option<DraftPickEvent> {
        let seat = self.seats.iter().find(|seat| seat.slot == slot)?;

        let need_hero = seat.hero.is_none();
        let need_ult = seat.ultimate.is_none();
        let need_basic = seat.basics.len() < usize::from(AD_BASIC_QUOTA);

        let mut candidates = Vec::new();
        if need_hero {
            for entry in &self.pool.heroes {
                if entry.taken_by.is_none() {
                    candidates.push(DraftChoice::Hero(entry.hero));
                }
            }
        }
        if need_basic || need_ult {
            for entry in &self.pool.abilities {
                if entry.taken_by.is_none()
                    && ((entry.is_ultimate && need_ult) || (!entry.is_ultimate && need_basic))
                {
                    candidates.push(DraftChoice::Ability(entry.ability));
                }
            }
        }
        let step = self.auto_pick_step;
        self.auto_pick_step = self.auto_pick_step.wrapping_add(1);
        let mut stream = rng.for_ability_draft(step);
        for _ in 0..candidates.len() {
            let index = stream.below(candidates.len() as u32) as usize;
            let choice = candidates.remove(index);
            if let Ok(event) = self.apply_pick(slot, choice, true) {
                return Some(event);
            }
        }
        None
    }

    /// Advances the turn timer by 1 tick; triggers [`Self::auto_pick_current`] when the clock
    /// reaches zero on an active turn.
    pub fn tick(&mut self, rng: &mut MatchRng) -> Option<DraftPickEvent> {
        if self.is_complete() {
            return None;
        }
        if self.ticks_remaining > 1 {
            self.ticks_remaining -= 1;
            None
        } else {
            self.auto_pick_current(rng)
        }
    }

    /// Auto-picks all remaining turns until the 5-round draft is complete.
    pub fn auto_complete(&mut self, rng: &mut MatchRng) -> Vec<DraftPickEvent> {
        let mut events = Vec::with_capacity(self.total_turns().saturating_sub(self.turn_cursor));
        while !self.is_complete() {
            events.extend(self.auto_pick_current(rng));
        }
        events
    }

    /// Finalizes a completed 5-round draft into ready-to-play [`Pick`]s and [`DraftedKit`]s
    /// sorted by [`SlotId`].
    pub fn finish(&self) -> Result<(Vec<Pick>, Vec<DraftedKit>), DraftError> {
        if !self.is_complete() {
            return Err(DraftError::DraftIncomplete {
                completed_turns: self.turn_cursor,
                total_turns: self.total_turns(),
            });
        }
        let mut picks = Vec::with_capacity(self.seats.len());
        let mut kits = Vec::with_capacity(self.seats.len());
        for seat in &self.seats {
            let hero = seat.hero.ok_or(DraftError::DraftIncomplete {
                completed_turns: self.turn_cursor,
                total_turns: self.total_turns(),
            })?;
            let ultimate = seat.ultimate.ok_or(DraftError::DraftIncomplete {
                completed_turns: self.turn_cursor,
                total_turns: self.total_turns(),
            })?;
            if seat.basics.len() != usize::from(AD_BASIC_QUOTA) {
                return Err(DraftError::DraftIncomplete {
                    completed_turns: self.turn_cursor,
                    total_turns: self.total_turns(),
                });
            }
            picks.push(Pick {
                slot: seat.slot,
                team: seat.team,
                hero,
            });
            let mut abilities = Vec::with_capacity(4);
            abilities.extend_from_slice(&seat.basics);
            abilities.push(ultimate);
            kits.push(DraftedKit {
                slot: seat.slot,
                abilities,
            });
        }
        Ok((picks, kits))
    }
}

fn draft_turn_order(sorted_seats: &[(SlotId, Team)], radiant_first: bool) -> Vec<SlotId> {
    let radiant: Vec<SlotId> = sorted_seats
        .iter()
        .filter(|&&(_, t)| t == Team::Radiant)
        .map(|&(s, _)| s)
        .collect();
    let dire: Vec<SlotId> = sorted_seats
        .iter()
        .filter(|&&(_, t)| t == Team::Dire)
        .map(|&(s, _)| s)
        .collect();

    let (first, second) = if radiant_first {
        (&radiant, &dire)
    } else {
        (&dire, &radiant)
    };
    let mut base_order = Vec::with_capacity(sorted_seats.len());
    let max_side = first.len().max(second.len());
    for i in 0..max_side {
        if let Some(&s) = first.get(i) {
            base_order.push(s);
        }
        if let Some(&s) = second.get(i) {
            base_order.push(s);
        }
    }
    base_order
}

fn draft_pool_with_reduced(
    deck: &[HeroId],
    seats: usize,
    extra: u8,
    reduced_of: impl Fn(HeroId) -> Option<&'static [AbilityId]>,
) -> (Vec<DraftHeroSlot>, Vec<DraftAbilitySlot>) {
    let count = (seats + usize::from(extra)).min(dotaoss_proto::MAX_AD_POOL_HEROES);
    let mut heroes = Vec::with_capacity(count);
    let mut abilities = Vec::with_capacity(count * 4);
    for &hero in &deck[..count] {
        heroes.push(DraftHeroSlot {
            hero,
            taken_by: None,
        });
        if let Some(reduced) = reduced_of(hero) {
            abilities.extend(
                reduced
                    .iter()
                    .copied()
                    .map(|id| draft_ability(hero, id, false)),
            );
        } else {
            let kit = draftable_kit(hero).expect("registered draft kit");
            abilities.extend(
                kit.basics
                    .iter()
                    .copied()
                    .map(|id| draft_ability(hero, id, false)),
            );
            abilities.push(draft_ability(hero, kit.ultimate, true));
        }
    }
    // Whenever reduced-pool heroes leave fewer spare abilities than seats need (e.g. `extra == 0`
    // or multiple reduced-pool heroes exceeding `extra`), draw one non-reduced donor's first basic
    // and ultimate per deficit seat.
    let reduced_count = heroes
        .iter()
        .filter(|slot| reduced_of(slot.hero).is_some())
        .count();
    let deficit = reduced_count.saturating_sub(count.saturating_sub(seats));
    for donor in deck[count..]
        .iter()
        .copied()
        .filter(|&hero| reduced_of(hero).is_none())
        .take(deficit)
    {
        let kit = draftable_kit(donor).expect("registered draft kit");
        abilities.push(draft_ability(donor, kit.basics[0], false));
        abilities.push(draft_ability(donor, kit.ultimate, true));
    }
    (heroes, abilities)
}

fn draft_pool(
    deck: &[HeroId],
    seats: usize,
    extra: u8,
) -> (Vec<DraftHeroSlot>, Vec<DraftAbilitySlot>) {
    draft_pool_with_reduced(deck, seats, extra, reduced_draft_pool)
}

fn draft_ability(hero: HeroId, ability: AbilityId, is_ultimate: bool) -> DraftAbilitySlot {
    DraftAbilitySlot {
        ability,
        source_hero: hero,
        is_ultimate,
        taken_by: None,
    }
}

/// A body, three basics and an ultimate for every seat, within the slot budget, out of the pool drawn; nothing when it does
/// not go round.
pub(super) fn initial_completion_with_reduced(
    seats: &[SeatDraftState],
    heroes: &[DraftHeroSlot],
    abilities: &[DraftAbilitySlot],
    reduced_of: impl Fn(HeroId) -> Option<&'static [AbilityId]>,
) -> Option<Vec<SeatDraftState>> {
    let mut completion: Vec<_> = seats
        .iter()
        .zip(heroes)
        .map(|(seat, entry)| {
            let (basics, ultimate) = if let Some(reduced) = reduced_of(entry.hero) {
                (reduced.to_vec(), None)
            } else {
                let kit = draftable_kit(entry.hero).expect("draftable body");
                (kit.basics.to_vec(), Some(kit.ultimate))
            };
            SeatDraftState {
                hero: Some(entry.hero),
                basics,
                ultimate,
                ..seat.clone()
            }
        })
        .collect();
    let reduced_indices: Vec<usize> = completion
        .iter()
        .enumerate()
        .filter_map(|(i, seat)| {
            seat.hero
                .is_some_and(|hero| reduced_of(hero).is_some())
                .then_some(i)
        })
        .collect();
    if !reduced_indices.is_empty() {
        let used = |id| {
            completion
                .iter()
                .any(|seat| seat.basics.contains(&id) || seat.ultimate == Some(id))
        };
        let available = |ultimate| {
            abilities
                .iter()
                .filter_map(|entry| {
                    (entry.is_ultimate == ultimate && !used(entry.ability)).then_some(entry.ability)
                })
                .collect::<Vec<_>>()
        };
        let (mut basics, mut ultimates) = (available(false), available(true));
        for index in reduced_indices {
            let seat = &mut completion[index];
            fill_draft_ability(seat, &mut basics, false)?;
            fill_draft_ability(seat, &mut ultimates, true)?;
        }
    }
    let fits = |seat: &SeatDraftState| draft_slot_count(seat) <= MAX_ABILITY_SLOTS;
    (completion.len() == seats.len() && completion.iter().all(fits)).then_some(completion)
}

fn initial_completion(
    seats: &[SeatDraftState],
    heroes: &[DraftHeroSlot],
    abilities: &[DraftAbilitySlot],
) -> Option<Vec<SeatDraftState>> {
    initial_completion_with_reduced(seats, heroes, abilities, reduced_draft_pool)
}

fn has_draft_pick(seat: &SeatDraftState, choice: DraftChoice) -> bool {
    match choice {
        DraftChoice::Hero(hero) => seat.hero == Some(hero),
        DraftChoice::Ability(ability) => {
            seat.ultimate == Some(ability) || seat.basics.contains(&ability)
        }
    }
}

fn assign_draft_pick(seat: &mut SeatDraftState, choice: DraftChoice, ultimate: bool) {
    match choice {
        DraftChoice::Hero(hero) => seat.hero = Some(hero),
        DraftChoice::Ability(ability) if ultimate => seat.ultimate = Some(ability),
        DraftChoice::Ability(ability) => seat.basics.push(ability),
    }
}

fn draft_abilities(seat: &SeatDraftState) -> Vec<AbilityId> {
    seat.basics.iter().copied().chain(seat.ultimate).collect()
}

fn draft_slot_count(seat: &SeatDraftState) -> usize {
    let abilities = draft_abilities(seat);
    active_slot_count(seat.hero, &abilities) + usize::from(AD_BASIC_QUOTA) + 1 - abilities.len()
}

fn fill_draft_ability(
    seat: &mut SeatDraftState,
    available: &mut Vec<AbilityId>,
    ultimate: bool,
) -> Option<()> {
    let mut abilities = draft_abilities(seat);
    let cheapest = available
        .iter()
        .copied()
        .enumerate()
        .min_by_key(|&(_, ability)| {
            abilities.push(ability);
            let count = active_slot_count(seat.hero, &abilities);
            abilities.pop();
            count
        })?
        .0;
    assign_draft_pick(
        seat,
        DraftChoice::Ability(available.remove(cheapest)),
        ultimate,
    );
    Some(())
}

/// Match-wide Ability Draft state stored in [`World`].
///
/// Contributes zero bytes to the world fingerprint when disabled (`enabled == false` and
/// `kits.is_empty()`), so All Pick matches keep bit-for-bit identical [`StateHash`] values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftedKits {
    pub enabled: bool,
    pub kits: Vec<DraftedKit>,
    /// Per-seat 8-slot bitmask (`1 << talent_slot` for `talent_slot` in `0..8`) recording which
    /// talent slots have already awarded their one-time Ability Draft fallback gold
    /// (`+250/+500/+750/+1250`).
    pub talent_gold_paid: Vec<(SlotId, u8)>,
}

impl DraftedKits {
    #[must_use]
    pub fn is_idle(&self) -> bool {
        !self.enabled && self.kits.is_empty() && self.talent_gold_paid.is_empty()
    }

    #[must_use]
    pub fn kit_for(&self, slot: SlotId) -> Option<&DraftedKit> {
        self.kits.iter().find(|k| k.slot == slot)
    }

    /// Marks `talent_slot` (`0..8`, corresponding to [`dotaoss_proto::TalentSlot`]) as having
    /// awarded Ability Draft fallback gold for `slot`.
    /// Returns `true` if this is the first time `slot` claimed fallback gold for `talent_slot`.
    pub fn claim_talent_gold(&mut self, slot: SlotId, talent_slot: u8) -> bool {
        if talent_slot >= dotaoss_proto::TalentSlot::COUNT {
            return false;
        }
        let bit = 1u8 << talent_slot;
        if let Some((_, mask)) = self.talent_gold_paid.iter_mut().find(|(s, _)| *s == slot) {
            if (*mask & bit) != 0 {
                return false;
            }
            *mask |= bit;
            true
        } else {
            self.talent_gold_paid.push((slot, bit));
            true
        }
    }

    /// Clears the paid talent-gold bitmask for `slot` (called on `Cheat::ResetHero`, which
    /// resets the seat's gold back to `STARTING_GOLD`).
    pub fn clear_talent_gold(&mut self, slot: SlotId) {
        self.talent_gold_paid.retain(|(s, _)| *s != slot);
    }
}

impl StateHash for DraftedKits {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.enabled && self.kits.is_empty() && self.talent_gold_paid.is_empty() {
            return;
        }
        fnv.u8(0xAD);
        self.enabled.state_hash(fnv);
        (self.kits.len() as u32).state_hash(fnv);
        for kit in &self.kits {
            kit.slot.state_hash(fnv);
            (kit.abilities.len() as u32).state_hash(fnv);
            for ability in &kit.abilities {
                ability.state_hash(fnv);
            }
        }
        if !self.talent_gold_paid.is_empty() {
            fnv.u8(0xAE);
            (self.talent_gold_paid.len() as u32).state_hash(fnv);
            for &(slot, mask) in &self.talent_gold_paid {
                slot.state_hash(fnv);
                mask.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DraftedKits {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            enabled: true,
            kits: vec![DraftedKit {
                slot: SlotId::of::<0>(),
                abilities: vec![
                    AbilityId::BERSERKERS_CALL,
                    AbilityId::BATTLE_HUNGER,
                    AbilityId::COUNTER_HELIX,
                    AbilityId::CULLING_BLADE,
                ],
            }],
            talent_gold_paid: vec![(SlotId::of::<0>(), 0b0001)],
        }
    }
}

/// Validates a slice of [`DraftedKit`]s against `picks`.
pub fn validate_drafted_kits(picks: &[Pick], kits: &[DraftedKit]) -> Result<(), DraftKitError> {
    if kits.len() != picks.len() {
        return Err(DraftKitError::KitCountMismatch {
            expected: picks.len(),
            got: kits.len(),
        });
    }
    for (i, kit) in kits.iter().enumerate() {
        let Some(pick) = picks.iter().find(|p| p.slot == kit.slot) else {
            return Err(DraftKitError::UnknownSeat { slot: kit.slot });
        };
        if kits[..i].iter().any(|other| other.slot == kit.slot) {
            return Err(DraftKitError::DuplicateSeat { slot: kit.slot });
        }
        if kit.abilities.is_empty() {
            return Err(DraftKitError::EmptyKit { slot: kit.slot });
        }
        if kit.abilities.len() > MAX_AD_KIT_ABILITIES {
            return Err(DraftKitError::TooManyAbilities {
                slot: kit.slot,
                count: kit.abilities.len(),
            });
        }
        for (j, &ability) in kit.abilities.iter().enumerate() {
            let valid = usize::from(ability.0) < dotaoss_core::ABILITY_COUNT
                && !dotaoss_core::ABILITIES[usize::from(ability.0)].every_unit
                && !is_linked_sub_ability(ability)
                && ability_def(ability).is_some_and(|def| !def.retired);
            if !valid {
                return Err(DraftKitError::InvalidAbility {
                    slot: kit.slot,
                    ability,
                });
            }
            if kit.abilities[..j].contains(&ability) {
                return Err(DraftKitError::DuplicateAbility {
                    slot: kit.slot,
                    ability,
                });
            }
        }
        let count = active_slot_count(Some(pick.hero), &kit.abilities);
        if count > MAX_ABILITY_SLOTS {
            return Err(DraftKitError::AbilitySlotBudget {
                slot: kit.slot,
                count,
            });
        }
    }
    Ok(())
}

/// Builds an Ability Draft [`AbilityBook`] for a `hero` body carrying `kit`.
///
/// Draft picks, linked casts and upgrades all receive stable ability-book
/// indices. Projection omits unavailable casts and resolves its compact slots
/// back to this order when a player sends a command.
#[must_use]
pub fn drafted_hero_kit(hero: HeroId, kit: &DraftedKit) -> AbilityBook {
    let tree = hero_def(hero).and_then(|def| def.talents);
    let talent_keys = if tree.is_none() {
        hero_talent_keys(hero)
    } else {
        None
    };

    AbilityBook {
        slots: expanded_slots(Some(hero), &kit.abilities),
        tree,
        talent_keys,
        talents: dotaoss_proto::Talents::default(),
        attribute_bonus: 0,
        free_levels: 0,
        edda_skill: None,
        layout: Default::default(),
        aoe_kept: Vec::new(),
    }
}

pub(crate) const LARGO_SONGS: [AbilityId; 3] = [
    AbilityId::LARGO_SONG_FIGHT_SONG,
    AbilityId::LARGO_SONG_DOUBLE_TIME,
    AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
];

pub(crate) fn ad_cancelled_parent(id: AbilityId) -> Option<AbilityId> {
    match id {
        AbilityId::FREEZING_FIELD_STOP => Some(AbilityId::FREEZING_FIELD),
        AbilityId::NOTHL_PROJECTION_END => Some(AbilityId::NOTHL_PROJECTION),
        AbilityId::NIGHTMARE_END => Some(AbilityId::NIGHTMARE),
        _ => None,
    }
}

fn situational_ad_button(id: AbilityId) -> bool {
    is_conditional_linked_slot(id)
        || dotaoss_core::is_linked_sub_ability(id) && id == AbilityId::JETPACK_TOGGLE
}

pub(crate) fn optional_ad_slot(id: AbilityId) -> bool {
    matches!(
        id,
        AbilityId::SIDE_GUNNER
            | AbilityId::TIME_WALK_REVERSE
            | AbilityId::CURSE_OF_THE_FOREST
            | AbilityId::BUNNY_HOP
            | AbilityId::WISP_SPIRITS_OUT
            | AbilityId::SPIT_CREEP
            | AbilityId::SUN_RAY_TOGGLE_MOVE
            | AbilityId::SWITCH_DISCIPLINE
    ) || situational_ad_button(id)
        || World::is_souvenir_slot(id)
        || (is_hero_innate(id) && ability_def(id).is_some_and(|def| def.passive))
        || ability_def(id)
            .is_some_and(|def| def.passive && (def.granted_by_shard || def.granted_by_scepter))
}

fn active_slot_count(hero: Option<HeroId>, abilities: &[AbilityId]) -> usize {
    expanded_slots(hero, abilities)
        .into_iter()
        .filter(|slot| {
            !optional_ad_slot(slot.id)
                && slot.id != AbilityId::FAN_OF_KNIVES
                && (dotaoss_core::ad_sai_action(slot.id)
                    || ability_def(slot.id).is_some_and(|def| !def.hidden))
                && !abilities
                    .iter()
                    .copied()
                    .chain(hero.and_then(hero_def).and_then(|def| def.innate))
                    .any(|parent| {
                        let scepter = scepter_granted_ability(parent);
                        let shard = shard_granted_ability(parent);
                        scepter == shard && scepter.is_some() && scepter == Some(slot.id)
                    })
        })
        .count()
}

fn expanded_slots(hero: Option<HeroId>, abilities: &[AbilityId]) -> Vec<AbilityState> {
    let mut slots: Vec<AbilityState> = Vec::new();
    let mut push = |id, level| {
        if !slots.iter().any(|slot| slot.id == id) {
            slots.push(AbilityState {
                id,
                level,
                cooldown: 0,
                auto_cast: id == AbilityId::SHADOW_POISON,
            });
        }
    };
    for &id in abilities {
        push(id, u8::from(is_hero_innate(id)));
    }
    let linked = abilities
        .iter()
        .flat_map(|&id| draft_bundle(id).iter().copied());
    for id in linked.clone().filter(|&id| !situational_ad_button(id)) {
        push(
            id,
            u8::from(matches!(id, AbilityId::STONE_CALLER | AbilityId::MISCHIEF)),
        );
    }
    let innate = hero.and_then(hero_def).and_then(|def| def.innate);
    if let Some(id) = innate {
        push(id, 1);
    }
    let grants = abilities.iter().copied().chain(innate).flat_map(|id| {
        scepter_granted_ability(id)
            .into_iter()
            .chain(shard_granted_ability(id))
    });
    for id in grants.clone().filter(|&id| !optional_ad_slot(id)) {
        push(id, 0);
        if id == AbilityId::GOBBLE_UP {
            push(AbilityId::SPIT_CREEP, 0);
        }
        if let Some(action) = dotaoss_core::replacement_action(id) {
            push(action, 0);
        }
    }
    for id in linked
        .filter(|&id| situational_ad_button(id))
        .chain(grants.filter(|&id| optional_ad_slot(id)))
    {
        push(id, 0);
        if id == AbilityId::GOBBLE_UP {
            push(AbilityId::SPIT_CREEP, 0);
        }
        if let Some(action) = dotaoss_core::replacement_action(id) {
            push(action, 0);
        }
    }
    if let Some(id) = innate {
        for &sub in draft_bundle(id) {
            push(sub, 1);
        }
    }
    slots
}

/// Runs a deterministic 5-round snake draft over the isolated draft RNG stream (`cfg.draft_rng()`),
/// replaces `cfg.picks` with the drafted hero bodies from the shared pool, and returns the
/// per-seat [`DraftedKit`]s.
pub fn apply_auto_ability_draft(cfg: &mut MatchConfig) -> Result<Vec<DraftedKit>, String> {
    let mut draft_rng = cfg.draft_rng();
    let draft_seats: Vec<(SlotId, Team)> = cfg.picks.iter().map(|p| (p.slot, p.team)).collect();
    let draft_cfg = AbilityDraftConfig {
        seat_count: draft_seats.len() as u8,
        ..AbilityDraftConfig::default()
    };
    let mut session = AbilityDraftSession::new(&mut draft_rng, &draft_seats, draft_cfg)
        .map_err(|e| format!("ability draft failed: {e}"))?;
    session.auto_complete(&mut draft_rng);
    let (picks, kits) = session
        .finish()
        .map_err(|e| format!("ability draft finish failed: {e}"))?;
    cfg.picks = picks;
    Ok(kits)
}

impl World {
    /// Creates a world at tick zero for an Ability Draft match with explicit per-seat
    /// [`DraftedKit`]s.
    pub fn new_ability_draft(
        cfg: &MatchConfig,
        kits: &[DraftedKit],
    ) -> Result<World, MatchConfigError> {
        cfg.validate()?;
        validate_drafted_kits(&cfg.picks, kits)
            .map_err(|error| MatchConfigError::DraftedKit { error })?;

        let mut sorted_kits = kits.to_vec();
        sorted_kits.sort_by_key(|k| k.slot.index());

        let map = map_of(cfg.map);
        let mut world = World::on_map_with_rules(map, cfg.rules);
        world.rng = cfg.rng();
        world.cheats = cfg.cheats;
        world.catalogue = cfg.catalogue;
        world.shop_stock = crate::game::fresh_stock(cfg.catalogue);
        world.immortal_structures = cfg.immortal_structures;
        world.immortal_heroes = cfg.immortal_heroes;
        world.skip_fountain_linger = crate::game::SkipFountainLinger(cfg.skip_fountain_linger);
        world.rule_overrides = crate::game::RuleOverrides {
            death_limit: cfg.death_limit_override,
            fixed_respawn: cfg.fixed_respawn_override,
        };
        world.drafted_kits = DraftedKits {
            enabled: true,
            kits: sorted_kits,
            talent_gold_paid: Vec::new(),
        }
        .into();
        world.spawn_modifiers = cfg.spawn_modifiers.clone();
        world.apply_spawn_modifiers_to_all();
        let mut events = cfg.economy_events.clone();
        events.sort_by_key(|event| event.tick);
        world.economy_events = crate::game::EconomySchedule(events.into());
        world.stand_up_objectives(cfg.rules.objectives);
        world.stand_up_runes(cfg.rules.runes);
        for pick in &cfg.picks {
            let mut seat = Seat::new(
                pick.slot,
                pick.team,
                pick.hero,
                rules::STARTING_GOLD - cfg.gold_lost_by(pick.slot),
                rules::STASH_SLOTS,
            );
            seat.item_clocks.push((
                dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
                world.schedule().scroll_first_ready(),
            ));
            world.seats.push(seat);
        }
        for index in 0..world.seats.len() {
            let at = world.hero_entry_position(index);
            let seat = &world.seats[index];
            let hero = world.spawn_hero(seat.team, at, seat.slot, seat.hero);
            world.seats[index].unit = Some(hero);
        }
        for seat in 0..world.seats.len() {
            world.stand_up_courier(seat);
        }
        world.init_neutral_crafting(cfg.neutral_items);
        world.settle();
        world.lay_passability();
        world.spawn_initial_zealots();
        world.tell_initial_hero_spawns();
        Ok(world)
    }

    /// Builds a fresh hero [`AbilityBook`] for `(slot, hero)`, respecting the seat's
    /// [`DraftedKit`] when Ability Draft mode is active.
    pub(crate) fn fresh_hero_book_for(&self, slot: SlotId, hero: HeroId) -> AbilityBook {
        if self.drafted_kits.enabled
            && let Some(kit) = self.drafted_kits.kit_for(slot)
        {
            let mut book = drafted_hero_kit(hero, kit);
            book.grant(1);
            book.slots
                .extend(self.interactions().map(|id| AbilityState {
                    id,
                    level: 1,
                    cooldown: 0,
                    auto_cast: false,
                }));
            crate::game::lay_out_invoked_spells(&mut book);
            crate::game::lay_out_disciplines(&mut book);
            crate::game::lay_out_shifts(&mut book);
            return book;
        }
        self.fresh_hero_book(hero)
    }

    /// Returns the hero body's innate ability id for `unit`, if `unit` has a `HeroId` with an innate.
    #[must_use]
    pub(crate) fn hero_innate(&self, unit: Entity) -> Option<AbilityId> {
        self.hero
            .get(unit)
            .and_then(|&hero| hero_def(hero))
            .and_then(|def| def.innate)
    }

    /// Returns whether `unit` owns `ability` either as a learned slot in its [`AbilityBook`]
    /// (`carried_level(unit, ability) > 0`) or as its hero body's innate ability.
    #[must_use]
    pub(crate) fn has_ability_or_innate(&self, unit: Entity, ability: AbilityId) -> bool {
        self.carried_level(unit, ability) > 0
            || (!self.wears_illusion(unit) && self.hero_innate(unit) == Some(ability))
    }

    /// Returns whether `unit`'s [`AbilityBook`] contains an active slot for `ability` (at any level).
    #[must_use]
    pub(crate) fn has_ability_slot(&self, unit: Entity, ability: AbilityId) -> bool {
        self.abilities
            .get(unit)
            .is_some_and(|book| book.active_entries().any(|(_, entry)| entry.id == ability))
    }

    pub(crate) fn ad_slot_visibility(&self, ability: AbilityId) -> Option<bool> {
        if !self.drafted_kits.enabled {
            return None;
        }
        if dotaoss_core::ad_sai_action(ability) {
            return Some(true);
        }
        matches!(
            ability,
            AbilityId::SPIT_CREEP | AbilityId::SUN_RAY_TOGGLE_MOVE | AbilityId::SWITCH_DISCIPLINE
        )
        .then_some(false)
    }

    pub(crate) fn ad_cast_range_override(&self, ability: AbilityId) -> Option<i32> {
        (self.drafted_kits.enabled && ability == AbilityId::POOF)
            .then_some(dotaoss_core::AD_POOF_RANGE)
    }

    pub(crate) const fn ad_contextual_hud_pair(parent: AbilityId, action: AbilityId) -> bool {
        parent.0 == AbilityId::GOBBLE_UP.0 && action.0 == AbilityId::SPIT_CREEP.0
    }

    pub(crate) fn ad_contextual_replacement(
        &self,
        entity: Entity,
        ability: AbilityId,
    ) -> Option<AbilityId> {
        (self.drafted_kits.enabled
            && ability == AbilityId::GOBBLE_UP
            && self.has_effect(entity, dotaoss_proto::EffectId::SNAPFIRE_GOBBLE_UP_BELLY))
        .then_some(AbilityId::SPIT_CREEP)
    }
}

/// Returns whether an ability slot is a non-point-spending automatic/innate/sub-ability slot.
#[must_use]
pub(crate) fn is_non_learnable_extra_ability(id: AbilityId) -> bool {
    is_hero_innate(id)
        || is_linked_sub_ability(id)
        || id == AbilityId::SIDE_GUNNER
        || dotaoss_core::NeutralAbility::of(id).is_some()
}

pub(crate) const fn is_conditional_linked_slot(id: AbilityId) -> bool {
    matches!(
        id,
        AbilityId::FREEZING_FIELD_STOP
            | AbilityId::NOTHL_PROJECTION_END
            | AbilityId::ICE_BLAST_RELEASE
            | AbilityId::KUNKKA_RETURN
            | AbilityId::RETURN_CHAKRAM
            | AbilityId::NIGHTMARE_END
            | AbilityId::TINY_TOSS_TREE
            | AbilityId::HOODWINK_SHARPSHOOTER_RELEASE
            | AbilityId::PRIMAL_SPRING_EARLY
            | AbilityId::UNTRANSFORM
            | AbilityId::TRANSFIGURATION
            | AbilityId::WHIRLING_AXES_MELEE
            | AbilityId::REEL_IN_AD
            | AbilityId::SONG_OF_THE_SIREN_CANCEL
            | AbilityId::REACTIVE_TAZER_STOP
            | AbilityId::FOCUSED_DETONATE
            | AbilityId::ILLUMINATE_END
            | AbilityId::SOLAR_BIND
            | AbilityId::MOVE_SPIRIT
            | AbilityId::RETURN_SPIRIT
            | AbilityId::TAME_THE_BEASTS_CRACK
            | AbilityId::LARGO_SONG_FIGHT_SONG
            | AbilityId::LARGO_SONG_DOUBLE_TIME
            | AbilityId::LARGO_SONG_GOOD_VIBRATIONS
            | AbilityId::WISP_TETHER_BREAK
    )
}

#[cfg(test)]
impl AbilityDraftSession {
    /// Takes every hero and ability of the pool, for nobody's kit.
    pub(crate) fn test_take_all(&mut self) {
        let taken = Some(SlotId::of::<0>());
        for hero in &mut self.pool.heroes {
            hero.taken_by = taken;
        }
        for ability in &mut self.pool.abilities {
            ability.taken_by = taken;
        }
    }
}

#[cfg(test)]
pub(crate) fn test_empty_seat(slot: SlotId, team: Team) -> SeatDraftState {
    SeatDraftState {
        slot,
        team,
        hero: None,
        basics: Vec::with_capacity(usize::from(AD_BASIC_QUOTA)),
        ultimate: None,
    }
}

#[cfg(test)]
pub(crate) fn test_draft_pool_with_reduced(
    deck: &[HeroId],
    seats: usize,
    extra: u8,
    reduced_of: impl Fn(HeroId) -> Option<&'static [AbilityId]>,
) -> (Vec<DraftHeroSlot>, Vec<DraftAbilitySlot>) {
    draft_pool_with_reduced(deck, seats, extra, reduced_of)
}

#[cfg(test)]
pub(crate) fn test_initial_completion_with_reduced(
    seats: &[SeatDraftState],
    heroes: &[DraftHeroSlot],
    abilities: &[DraftAbilitySlot],
    reduced_of: impl Fn(HeroId) -> Option<&'static [AbilityId]>,
) -> Vec<SeatDraftState> {
    initial_completion_with_reduced(seats, heroes, abilities, reduced_of)
        .expect("a legal kit for every seat")
}
