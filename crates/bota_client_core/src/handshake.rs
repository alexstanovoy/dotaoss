//! The match session checks a welcome against its own game data and the
//! seat's picks. Wire transport never depends on the catalogue or rules.

use crate::session::SessionError;
use bota_core::{Catalogue, rules};
use bota_proto::{HeroId, LobbySlot, MatchInfo, PickPhase, PlayerId, ServerMsg, SlotId, TickMode};

pub use bota_wire::Seated;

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
        .ok_or(SessionError::NoPickForSeat(seated.slot.0))?;
    if let Some(expected) = seated.hero
        && pick.hero != expected
    {
        return Err(SessionError::WrongSeatHero {
            slot: seated.slot.0,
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
    pub tick_rate: u16,
    pub mode: Option<TickMode>,
    pub slots: Vec<LobbySlot>,
    /// Whether two seats may pick the same hero.
    pub same_heroes: bool,
    /// The heroes a seat may pick; one is a forced pick, already made for the seat.
    pub heroes: Vec<HeroId>,
    /// The selection clock as last told, with the message that told it.
    pub pick: PickPhase,
    /// The items a match started now would play with, as last told; none until told, or when
    /// this build does not hold them as told (a server of other items refuses it then).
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
            } => {
                self.me = Some(*player_id);
                self.slot = *slot;
                self.tick_rate = *tick_rate;
                self.mode = Some(*mode);
            }
            ServerMsg::LobbyState {
                slots,
                same_heroes,
                pick,
                heroes,
                catalogue,
            } => {
                self.slots.clone_from(slots);
                self.same_heroes = *same_heroes;
                self.pick = pick.clone();
                self.heroes.clone_from(heroes);
                self.catalogue = Catalogue::agreeing(*catalogue);
            }
            _ => {}
        }
    }

    /// The active Captains Mode draft state, when the lobby is in Captains Mode.
    pub fn cm_state(&self) -> Option<&bota_proto::CaptainsModeState> {
        match &self.pick {
            PickPhase::CaptainsMode(state) => Some(state),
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
        })
    }
}

/// A name the server would show as it is (cut to its length): 1 to
/// [`rules::MAX_ANNOUNCED_NAME_BYTES`] bytes, trimmed, of text that keeps
/// the chat's character rules ([`bota_core::name_fault`]).
pub(crate) fn validate_name(name: &str) -> std::io::Result<()> {
    match bota_core::name_fault(name) {
        None => Ok(()),
        Some(fault) => Err(std::io::Error::other(format!(
            "client name {name:?} is unfit ({fault:?}): 1 to {} bytes, trimmed, without \
control, bidi or invisible characters",
            rules::MAX_ANNOUNCED_NAME_BYTES
        ))),
    }
}
