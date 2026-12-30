//! A validated script pack can be instantiated repeatedly with independent VM keys.
use super::{
    NativeError,
    worker::{draft_frame, replay_draft_frames, setup},
};
use crate::{BindingError, BotSeat, Keys, Limits, LuaTeam, ModuleBank, modules::Sources};
use dotaoss_client_sdk::Lobby;
use dotaoss_proto::{MapId, RulePreset, ServerMsg, Team};
use std::sync::Arc;

pub use super::worker::DraftOutcome;

pub struct Pack {
    sources: Arc<Sources>,
    limits: Limits,
}

impl Pack {
    pub fn new(bank: ModuleBank, limits: Limits) -> Result<Self, BindingError> {
        Ok(Self {
            sources: bank.freeze(limits)?,
            limits,
        })
    }

    pub fn workshop(&self) -> bool {
        self.sources.prepare
    }

    pub fn team(
        &self,
        side: Team,
        seats: &[BotSeat],
        initialization_fuel: u64,
        keys: Keys,
    ) -> Result<LuaTeam, BindingError> {
        self.team_with_aot_explain(side, seats, initialization_fuel, keys, false)
    }

    pub fn team_with_aot_explain(
        &self,
        side: Team,
        seats: &[BotSeat],
        initialization_fuel: u64,
        keys: Keys,
        aot_explain: bool,
    ) -> Result<LuaTeam, BindingError> {
        LuaTeam::new_with_sources(
            side,
            seats,
            self.limits,
            initialization_fuel,
            keys,
            false,
            true,
            &[],
            self.sources.clone(),
            aot_explain,
        )
    }
}

impl LuaTeam {
    pub fn draft(
        &mut self,
        map: MapId,
        rules: RulePreset,
        lobby: &Lobby,
        tick: u32,
        prior_failures: &mut u32,
    ) -> Result<DraftOutcome, NativeError> {
        self.refresh_selection_lobby(map, rules, lobby)
            .map_err(setup)?;
        draft_frame(self, tick, prior_failures)
    }

    pub fn replay_selection(
        &mut self,
        map: MapId,
        rules: RulePreset,
        frames: &[ServerMsg],
    ) -> Result<(), NativeError> {
        replay_draft_frames(self, map, rules, frames)
    }
}

/// Read optional animation timing from the same installed game as the native CLI.
pub fn prepare_activity_profiles(
    banks: &mut [ModuleBank],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    #[cfg(target_os = "linux")]
    {
        let game = match std::env::var_os("DOTAOSS_DOTA_PATH") {
            Some(path) => Some(heatel::locate::locate_game_dir(
                heatel_dota::locate::DOTA_GAME,
                Some(std::path::Path::new(&path)),
            )?),
            None => heatel_dota::locate::find_game_dir(None),
        };
        if let Some(game) = game {
            for bank in banks {
                super::timing_profiles::populate(bank, Some(&game))
                    .map_err(std::io::Error::other)?;
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = banks;
    Ok(())
}
