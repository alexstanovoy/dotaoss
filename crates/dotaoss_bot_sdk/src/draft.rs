//! Draft proposals and fallback choices over the public lobby.
use dotaoss_proto::{CaptainsModePhase, CaptainsModeState, HeroId, SlotId, Team};

pub const SELECTION_TICKS: u32 = (dotaoss_core::rules::PICK_SECS
    + dotaoss_core::rules::PICK_PENALTY_SECS) as u32
    * dotaoss_core::rules::TICKS_PER_SECOND;
pub const MAX_FRAMES: u32 = SELECTION_TICKS / dotaoss_client_sdk::DRAFT_FRAME_TICKS;
pub const CM_SELECTION_TICKS: u32 = dotaoss_client_sdk::captains_mode_draft_duration().as_secs()
    as u32
    * dotaoss_core::rules::TICKS_PER_SECOND;
pub const MAX_CM_FRAMES: u32 = CM_SELECTION_TICKS / dotaoss_client_sdk::DRAFT_FRAME_TICKS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotSeat {
    pub slot: SlotId,
    pub hero: HeroId,
}

/// A Captains Mode lobby action emitted by `hero_selection.lua` during a selection frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmAction {
    /// Claim `slot` as captain for the script's team (`SetCMCaptain`).
    SetCaptain { slot: SlotId },
    /// Ban `hero` as the active banning team's captain (`CMBanHero`).
    Ban { hero: HeroId },
    /// Draft-pick `hero` as the active picking team's captain (`CMPickHero`).
    Pick { hero: HeroId },
}

pub fn cm_captain_for(cm: &CaptainsModeState, team: Team) -> Option<SlotId> {
    match team {
        Team::Radiant => cm.radiant_captain,
        Team::Dire => cm.dire_captain,
        _ => None,
    }
}

pub fn cm_team_picks(cm: &CaptainsModeState, team: Team) -> &[HeroId] {
    match team {
        Team::Radiant => &cm.radiant_picks,
        Team::Dire => &cm.dire_picks,
        _ => &[],
    }
}

pub fn cm_hero_available(cm: &CaptainsModeState, hero: HeroId) -> bool {
    !cm.bans.contains(&hero) && !cm.radiant_picks.contains(&hero) && !cm.dire_picks.contains(&hero)
}

/// Try the seat's requested hero first and then the disclosed roster in order.
pub fn fallback(preferred: Option<HeroId>, heroes: &[HeroId]) -> impl Iterator<Item = HeroId> + '_ {
    preferred.into_iter().chain(heroes.iter().copied())
}

/// Fallback for a side without an active selection callback. A host with human players may
/// withhold the suggested captain until the end of the captain selection window.
pub fn cm_fallback(
    cm: &CaptainsModeState,
    team: Team,
    heroes: &[HeroId],
    captain: Option<SlotId>,
    preferred: Option<HeroId>,
) -> Option<CmAction> {
    match cm.phase {
        CaptainsModePhase::CaptainPick if cm_captain_for(cm, team).is_none() => {
            captain.map(|slot| CmAction::SetCaptain { slot })
        }
        CaptainsModePhase::Ban { team: active, .. } if active == team => heroes
            .iter()
            .copied()
            .find(|&hero| cm_hero_available(cm, hero))
            .map(|hero| CmAction::Ban { hero }),
        CaptainsModePhase::Pick { team: active, .. } if active == team => {
            fallback(preferred, heroes)
                .find(|&hero| cm_hero_available(cm, hero))
                .map(|hero| CmAction::Pick { hero })
        }
        _ => None,
    }
}
