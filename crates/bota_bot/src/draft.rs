//! Draft proposals and fallback choices over the public lobby.
use bota_proto::{HeroId, SlotId, Team, CaptainsModeState};

pub const SELECTION_TICKS: u32 = (bota_core::rules::PICK_SECS + bota_core::rules::PICK_PENALTY_SECS) as u32
    * bota_core::rules::TICKS_PER_SECOND;
pub const MAX_FRAMES: u32 = SELECTION_TICKS / 2;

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
