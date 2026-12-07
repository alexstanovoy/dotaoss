//! The server's pick and ready rules driven by a deterministic local clock.

use bota_core::{Catalogue, DOTA_ID, HEROES, rules};
use bota_proto::{
    HeroId, MapId, PickPhase, PlayerId, Role, RulePreset, ServerMsg, SlotId, Team, TickMode,
};

use super::{LocalError, LocalMatch, LocalMessage};
use crate::{
    game::{MatchConfig, MatchSecrets, OrderDelay},
    lobby::Roster,
};

/// A fully seated local bot lobby. Full Dota slots are Radiant 0–4 and Dire 5–9;
/// Solo Mid has one slot per side.
pub struct LocalLobby {
    roster: Roster,
    map: MapId,
    rules: RulePreset,
    secrets: MatchSecrets,
    same_heroes: bool,
}

impl LocalLobby {
    pub fn new(
        map: MapId,
        rules: RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, LocalError> {
        let seats_per_side = match (map, rules) {
            (DOTA_ID, RulePreset::Default) => 5,
            (DOTA_ID, RulePreset::SoloMid) => 1,
            _ => {
                return Err(config_error(
                    "the local lobby supports map 'dota' with rules 'default' or 'solo_mid'",
                ));
            }
        };
        let mut roster = Roster::new(2 * seats_per_side, false);
        for seat in &mut roster.seats {
            seat.team = if seat.slot.0 < seats_per_side {
                Team::Radiant
            } else {
                Team::Dire
            };
            seat.hold(
                player(seat.slot),
                format!("arena{}", seat.slot.0),
                Role::Bot,
                None,
            );
        }
        Ok(Self {
            roster,
            map,
            rules,
            secrets: MatchSecrets::seeded(seed),
            same_heroes,
        })
    }

    /// The same public lobby message a network seat would read during selection.
    pub fn state(&self, elapsed_ms: u32) -> ServerMsg {
        let pick = if self.roster.all_locked_in() {
            PickPhase::Tactical { left_ms: 0 }
        } else {
            PickPhase::Selecting {
                left_ms: (rules::PICK_SECS as u32 * 1000).saturating_sub(elapsed_ms),
            }
        };
        ServerMsg::LobbyState {
            slots: self.roster.lobby_slots(),
            heroes: (0..HEROES.len() as u16).map(HeroId).collect(),
            same_heroes: self.same_heroes,
            pick,
            catalogue: Catalogue::FULL.prefix(),
        }
    }

    /// Applies the server's pick and ready messages for one local seat.
    pub fn pick_and_ready(&mut self, slot: SlotId, hero: HeroId) -> bool {
        bota_core::hero_def(hero).is_some()
            && self
                .roster
                .pick(player(slot), hero, self.same_heroes, 0, false)
            && self.roster.set_ready(player(slot), true)
    }

    /// Starts lockstep once every seat is ready. Bot-only lobbies skip the tactical wait.
    pub fn start(self) -> Result<(LocalMatch, Vec<Vec<LocalMessage>>), LocalError> {
        if !self.roster.all_locked_in() {
            return Err(config_error(
                "local lobby must lock in every seat before the match",
            ));
        }
        let config = MatchConfig {
            match_id: self.secrets.match_id,
            master_key: self.secrets.master_key,
            stream: self.secrets.stream,
            picks: self.roster.picks(),
            map: self.map,
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 0,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            starting_gold_lost: Vec::new(),
            rules: bota_core::rules_for(self.map, self.rules),
            catalogue: Catalogue::FULL,
            economy_events: Vec::new(),
            neutral_items: MatchConfig::default_neutral_items(self.map, self.rules),
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
        };
        LocalMatch::new_shared(&config, &[OrderDelay::NONE], false)
    }
}

fn player(slot: SlotId) -> PlayerId {
    PlayerId(u32::from(slot.0))
}

fn config_error(message: &str) -> LocalError {
    LocalError::Config {
        message: message.to_owned(),
    }
}
