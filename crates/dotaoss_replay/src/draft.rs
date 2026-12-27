//! Unified pre-match draft recording and team-POV redaction shared by live servers and replay
//! converters.

use dotaoss_proto::{
    CaptainsModePhase, DraftFacts, GameSpan, HeroId, LobbySlot, PickPhase, SlotId, Team,
};
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
use dotaoss_proto::{ReplayRecord, ServerMsg};

#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
use crate::meta::{DraftStepKind, MetaRecord};
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
use crate::writer::ReplayWriter;

/// Stable phase codes recorded in [`MetaRecord::DraftPhase::phase`].
pub mod phase {
    pub const WAITING: u8 = 0;
    pub const PICKING: u8 = 1;
    pub const PENALTY: u8 = 2;
    pub const TACTICAL: u8 = 3;
    pub const CM_INTRO: u8 = 4;
    pub const CM_CAPTAIN_PICK: u8 = 5;
    pub const CM_BAN: u8 = 6;
    pub const CM_PICK: u8 = 7;
    pub const CM_HERO_ASSIGN: u8 = 8;
    pub const ABILITY_DRAFT: u8 = 9;
}

/// Maps a [`PickPhase`] to its durable [`MetaRecord::DraftPhase::phase`] discriminant.
#[must_use]
pub const fn phase_code(pick: &PickPhase) -> u8 {
    match pick {
        PickPhase::Waiting => phase::WAITING,
        PickPhase::Selecting { .. } => phase::PICKING,
        PickPhase::Late { .. } => phase::PENALTY,
        PickPhase::Tactical { .. } => phase::TACTICAL,
        PickPhase::CaptainsMode(cm) => match cm.phase {
            CaptainsModePhase::Intro => phase::CM_INTRO,
            CaptainsModePhase::CaptainPick => phase::CM_CAPTAIN_PICK,
            CaptainsModePhase::Ban { .. } => phase::CM_BAN,
            CaptainsModePhase::Pick { .. } => phase::CM_PICK,
            CaptainsModePhase::HeroAssign => phase::CM_HERO_ASSIGN,
        },
        PickPhase::AbilityDraft(_) => phase::ABILITY_DRAFT,
    }
}

/// Converts a playable [`Team`] into its durable metadata side index (`0` Radiant, `1` Dire).
#[must_use]
pub const fn team_side(team: Team) -> Option<u8> {
    match team {
        Team::Radiant => Some(0),
        Team::Dire => Some(1),
        Team::Neutral | Team::Demo => None,
    }
}

/// Redacts private opposing draft intentions (`considered`, `inspected`, `lanes`) and opposing
/// `hidden` entries from `facts` when building a team-POV recording for `viewer`.
///
/// `roster` maps each seat slot to its team. Any slot absent from `roster` is treated as not
/// belonging to `viewer` and stripped conservatively.
#[must_use]
pub fn redact_draft_facts_for_team(
    facts: &DraftFacts,
    viewer: Team,
    roster: &[(SlotId, Team)],
) -> DraftFacts {
    let is_friendly = |slot: SlotId| {
        roster
            .iter()
            .any(|&(roster_slot, team)| roster_slot == slot && team == viewer)
    };
    DraftFacts {
        bans: facts.bans.clone(),
        hidden: facts
            .hidden
            .iter()
            .copied()
            .filter(|&(team, _)| team == viewer)
            .collect(),
        considered: facts
            .considered
            .iter()
            .copied()
            .filter(|&(slot, _)| is_friendly(slot))
            .collect(),
        inspected: facts
            .inspected
            .iter()
            .copied()
            .filter(|&(slot, _)| is_friendly(slot))
            .collect(),
        lanes: facts
            .lanes
            .iter()
            .copied()
            .filter(|&(slot, _)| is_friendly(slot))
            .collect(),
    }
}

/// One pre-match draft update emitted through the shared [`record_draft_update`] helper.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftUpdate {
    /// Wall time elapsed since the lobby opened.
    pub since_open: GameSpan,
    /// Optional lobby snapshot carrying seats, pool, and active pick phase.
    pub lobby: Option<LobbySnapshot>,
    /// Optional additional draft facts (public bans, hidden bans, intentions, lane plans).
    pub facts: Option<DraftFacts>,
}

/// Borrow-free payload for emitting [`ServerMsg::LobbyState`] through [`DraftUpdate`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LobbySnapshot {
    pub slots: Vec<LobbySlot>,
    pub same_heroes: bool,
    pub pick: PickPhase,
    pub heroes: Vec<HeroId>,
}

/// Writes a unified pre-match draft update (`LobbyClock`, optional `Msg(LobbyState)`, optional
/// `DraftFacts`) into `writer` so live servers and replay converters share one recording path.
///
/// When `pov` is `Some((team, roster))`, enemy `considered`, `inspected`, `lanes`, and `hidden`
/// entries are redacted before writing.
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
pub fn record_draft_update(
    writer: &mut ReplayWriter,
    update: DraftUpdate,
    pov: Option<(Team, &[(SlotId, Team)])>,
) {
    writer.record(&ReplayRecord::LobbyClock {
        since_open: update.since_open,
    });
    if let Some(lobby) = update.lobby {
        writer.record(&ReplayRecord::Msg(ServerMsg::LobbyState {
            slots: lobby.slots,
            same_heroes: lobby.same_heroes,
            pick: Box::new(lobby.pick),
            heroes: lobby.heroes,
        }));
    }
    if let Some(facts) = update.facts {
        let filtered = match pov {
            Some((team, roster)) => redact_draft_facts_for_team(&facts, team, roster),
            None => facts,
        };
        writer.record(&ReplayRecord::DraftFacts(Box::new(filtered)));
    }
}

/// Convenience helper for recording a draft opener into `.meta` through [`ReplayWriter`].
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
pub fn record_draft_opened(writer: &mut ReplayWriter, mode: u32, first_pick: Option<Team>) {
    writer.record_draft_meta(MetaRecord::DraftOpened {
        mode,
        first_pick: first_pick.and_then(team_side),
    });
}

/// Convenience helper for recording a single draft step (ban, pick, ability pick, or captain)
/// into `.meta` through [`ReplayWriter`].
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
pub fn record_draft_step(
    writer: &mut ReplayWriter,
    at_ms: u32,
    kind: DraftStepKind,
    team: Option<Team>,
    slot: Option<SlotId>,
    hero: Option<HeroId>,
    ability: Option<dotaoss_proto::AbilityId>,
) {
    writer.record_draft_meta(MetaRecord::DraftStep {
        at_ms,
        kind,
        team: team.and_then(team_side),
        slot: slot.map(SlotId::index),
        hero: hero.map(|id| id.0),
        ability: ability.map(|id| id.0),
    });
}

/// Convenience helper for recording a draft phase transition into `.meta` through [`ReplayWriter`].
#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
pub fn record_draft_phase(writer: &mut ReplayWriter, at_ms: u32, phase: u8) {
    writer.record_draft_meta(MetaRecord::DraftPhase { at_ms, phase });
}
