//! Facts from the lobby, including the terms a seated match must satisfy.

use std::time::Duration;

use crate::session::SessionError;
use dotaoss_core::Catalogue;
#[cfg(any(feature = "transport", feature = "web"))]
use dotaoss_core::rules;
#[cfg(any(feature = "transport", feature = "web"))]
use dotaoss_proto::TickRate;
use dotaoss_proto::{
    HeroId, LobbySlot, MatchInfo, PickPhase, PlayerId, SeatKey, ServerMsg, SlotId, TickMode,
};

pub use dotaoss_proto::Seated;

/// Selection decision callbacks advance two match ticks per frame (15 Hz at Dota's 30 Hz rate).
pub const DRAFT_FRAME_TICKS: u32 = 2;

/// Total base, reserve, and hero-assignment duration of a standard Dota 7.42a Captains Mode
/// draft, summed directly from [`dotaoss_core`]'s Captains Mode schedule constants.
pub const fn captains_mode_draft_duration() -> Duration {
    let mut steps_ms = 0u64;
    let mut index = 0;
    while index < dotaoss_core::CM_DRAFT_ORDER.len() {
        steps_ms += dotaoss_core::CM_DRAFT_ORDER[index].base_ms as u64;
        index += 1;
    }
    let draft_ms = dotaoss_core::CM_INTRO_MS as u64
        + dotaoss_core::CM_CAPTAIN_PICK_MS as u64
        + steps_ms
        + 2 * dotaoss_core::CM_RESERVE_MS as u64
        + dotaoss_core::CM_HERO_ASSIGN_MS as u64;
    Duration::from_millis(draft_ms)
}

/// Wire headroom across the three lobby phase transitions (join, draft-to-tactical,
/// tactical-to-match-start), bounded by [`dotaoss_wire::DEFAULT_IO_TIMEOUT`] per transition.
#[cfg(any(feature = "transport", feature = "web"))]
const LOBBY_PHASE_TRANSITIONS: u64 = 3;
#[cfg(any(feature = "transport", feature = "web"))]
const LOBBY_IO_GRACE_SECS: u64 =
    dotaoss_wire::DEFAULT_IO_TIMEOUT.as_secs() * LOBBY_PHASE_TRANSITIONS;

/// All timeouts run from the start of the wait, including across welcomes.
#[cfg(any(feature = "transport", feature = "web"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LobbyTiming {
    pub timeout: Duration,
    pub captains_timeout: Duration,
    pub ability_draft_timeout: Duration,
    pub frame: Duration,
}

#[cfg(any(feature = "transport", feature = "web"))]
impl LobbyTiming {
    /// Draft decision cadence for a match running at `rate` (two match ticks, rounded up to ms).
    pub const fn frame_for_rate(rate: TickRate) -> Duration {
        Duration::from_millis((DRAFT_FRAME_TICKS as u64 * 1_000).div_ceil(rate.per_second() as u64))
    }

    /// Standard lobby deadlines and frame cadence derived from `dotaoss_core` match/lobby rules
    /// and `rate`.
    pub const fn for_tick_rate(rate: TickRate) -> Self {
        let standard_secs = rules::PICK_SECS
            + rules::PICK_PENALTY_SECS
            + rules::TACTICAL_SECS
            + LOBBY_IO_GRACE_SECS;
        let captains_ms = captains_mode_draft_duration().as_millis() as u64
            + (rules::CAPTAINS_MODE_TACTICAL_SECS + LOBBY_IO_GRACE_SECS) * 1_000;
        let ability_draft_secs = dotaoss_proto::limits::MAX_SEATS as u64
            * dotaoss_proto::AD_DRAFT_ROUNDS as u64
            * rules::ABILITY_DRAFT_TURN_SECS
            + rules::TACTICAL_SECS
            + LOBBY_IO_GRACE_SECS;
        Self {
            timeout: Duration::from_secs(standard_secs),
            captains_timeout: Duration::from_millis(captains_ms),
            ability_draft_timeout: Duration::from_secs(ability_draft_secs),
            frame: Self::frame_for_rate(rate),
        }
    }

    /// Lobby deadlines and frame cadence for a welcomed seat's announced tick rate,
    /// falling back to [`TickRate::DOTA`] if the welcome carried an invalid rate.
    pub fn for_seat(seat: &Seated) -> Self {
        let rate = TickRate::new(seat.tick_rate).unwrap_or(TickRate::DOTA);
        Self::for_tick_rate(rate)
    }
}

#[cfg(any(feature = "transport", feature = "web"))]
impl Default for LobbyTiming {
    fn default() -> Self {
        Self::for_tick_rate(TickRate::DOTA)
    }
}

/// Checks the match start against the welcome and the seat's pick.
pub(crate) fn check_match(seated: &Seated, info: &MatchInfo) -> Result<(), SessionError> {
    if info.tick_rate != seated.tick_rate {
        return Err(SessionError::TickRateMismatch {
            start: info.tick_rate,
            welcome: seated.tick_rate,
        });
    }
    if info.mode != seated.mode {
        return Err(SessionError::ModeMismatch {
            start: info.mode,
            welcome: seated.mode,
        });
    }
    let pick = info
        .picks
        .iter()
        .find(|pick| pick.slot == seated.slot)
        .ok_or(SessionError::NoPickForSeat(seated.slot.index()))?;
    if let Some(expected) = seated.hero
        && pick.hero != expected
    {
        return Err(SessionError::WrongSeatHero {
            slot: seated.slot.index(),
            actual: pick.hero,
            expected,
        });
    }
    Ok(())
}

/// What the lobby phase has told: who the connection is, its seat, the
/// match's pace and who sits where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lobby {
    pub me: Option<PlayerId>,
    /// The seat assigned, if the server assigned one.
    pub slot: Option<SlotId>,
    /// Server-minted (or reserved) rejoin key for [`Self::slot`]; populated only when seated.
    pub rejoin: Option<SeatKey>,
    pub tick_rate: u16,
    pub mode: Option<TickMode>,
    pub slots: Vec<LobbySlot>,
    /// Whether two seats may pick the same hero.
    pub same_heroes: bool,
    /// The heroes a seat may pick; one is a forced pick, already made for the seat.
    pub heroes: Vec<HeroId>,
    /// The selection clock as last told, with the message that told it.
    pub pick: PickPhase,
    /// The item catalogue of this build (`Some(Catalogue::FULL)` once `LobbyState` is received).
    pub catalogue: Option<Catalogue>,
}

impl Lobby {
    /// Takes in a lobby-phase message; others are not its business.
    pub fn observe(&mut self, msg: &ServerMsg) {
        match msg {
            ServerMsg::Welcome {
                player_id,
                slot,
                tick_rate,
                mode,
                rejoin,
            } => {
                self.me = Some(*player_id);
                self.slot = *slot;
                self.rejoin = slot.map(|_| *rejoin);
                self.tick_rate = *tick_rate;
                self.mode = Some(*mode);
            }
            ServerMsg::LobbyState {
                slots,
                same_heroes,
                pick,
                heroes,
            } => {
                self.slots.clone_from(slots);
                self.same_heroes = *same_heroes;
                self.pick = (**pick).clone();
                self.heroes.clone_from(heroes);
                self.catalogue = Some(Catalogue::FULL);
            }
            _ => {}
        }
    }

    /// The active Captains Mode draft state, when the lobby is in Captains Mode.
    pub fn cm_state(&self) -> Option<&dotaoss_proto::CaptainsModeState> {
        match &self.pick {
            PickPhase::CaptainsMode(state) => Some(state),
            _ => None,
        }
    }

    /// The active Ability Draft snapshot, when the lobby is in Ability Draft.
    pub fn ad_state(&self) -> Option<&dotaoss_proto::AbilityDraftSnapshot> {
        match &self.pick {
            PickPhase::AbilityDraft(state) => Some(state),
            _ => None,
        }
    }

    /// The seat the welcome assigned.
    pub fn seated(&self) -> Option<Seated> {
        Some(Seated {
            player: self.me?,
            slot: self.slot?,
            tick_rate: self.tick_rate,
            mode: self.mode?,
            hero: None,
            rejoin: self.rejoin,
        })
    }
}
