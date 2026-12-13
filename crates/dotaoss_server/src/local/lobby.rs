//! The server's pick and ready rules driven by a deterministic local clock.

use dotaoss_core::{CaptainsModeConfig, CaptainsModeDraft, Catalogue, DOTA_ID, HEROES, rules};
use dotaoss_proto::{
    CaptainsModeState, HeroId, MapId, PickPhase, PlayerId, Role, RulePreset, ServerMsg, SlotId,
    Team, TickMode,
};
use rand_chacha::rand_core::Rng as _;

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
    cm: Option<CaptainsModeDraft>,
}

impl LocalLobby {
    pub fn new(
        map: MapId,
        rules: RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, LocalError> {
        Self::new_inner(map, rules, seed, same_heroes, None)
    }

    /// Like [`LocalLobby::new`], with an explicit Captains Mode configuration
    /// (for deterministic side choice or custom phase timers in tests).
    pub fn with_cm_config(
        map: MapId,
        seed: u64,
        cm_config: CaptainsModeConfig,
    ) -> Result<Self, LocalError> {
        Self::new_inner(map, RulePreset::CaptainsMode, seed, false, Some(cm_config))
    }

    fn new_inner(
        map: MapId,
        rules: RulePreset,
        seed: u64,
        same_heroes: bool,
        cm_config: Option<CaptainsModeConfig>,
    ) -> Result<Self, LocalError> {
        let seats_per_side = match (map, rules) {
            (DOTA_ID, RulePreset::Default | RulePreset::CaptainsMode) => 5,
            (DOTA_ID, RulePreset::SoloMid) => 1,
            _ => {
                return Err(config_error(
                    "the local lobby supports map 'dota' with rules 'default', 'solo_mid', or 'captains_mode'",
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
        let secrets = MatchSecrets::seeded(seed);
        let same_heroes = if rules == RulePreset::CaptainsMode {
            false
        } else {
            same_heroes
        };
        let cm = if rules == RulePreset::CaptainsMode {
            let cm_seed = secrets.hero_stream().next_u64();
            let config = cm_config.unwrap_or_else(|| CaptainsModeConfig::from_seed(cm_seed));
            let radiant_slots: Vec<SlotId> = roster
                .seats
                .iter()
                .filter(|s| s.team == Team::Radiant)
                .map(|s| s.slot)
                .collect();
            let dire_slots: Vec<SlotId> = roster
                .seats
                .iter()
                .filter(|s| s.team == Team::Dire)
                .map(|s| s.slot)
                .collect();
            let pool: Vec<HeroId> = (0..HEROES.len() as u16).map(HeroId).collect();
            Some(
                CaptainsModeDraft::new(config, cm_seed, pool, &radiant_slots, &dire_slots)
                    .map_err(|err| config_error(&format!("invalid captains mode setup: {err}")))?,
            )
        } else {
            None
        };
        Ok(Self {
            roster,
            map,
            rules,
            secrets,
            same_heroes,
            cm,
        })
    }

    /// Whether this lobby runs a Captains Mode draft.
    pub fn is_captains_mode(&self) -> bool {
        self.cm.is_some()
    }

    /// Reference to the underlying Captains Mode draft state machine, when active.
    pub fn cm_draft(&self) -> Option<&CaptainsModeDraft> {
        self.cm.as_ref()
    }

    /// Current Captains Mode wire state while the draft or hero assignment is active.
    pub fn cm_state(&self) -> Option<CaptainsModeState> {
        self.cm.as_ref().and_then(CaptainsModeDraft::state)
    }

    /// Whether the Captains Mode draft and hero assignment have finished.
    pub fn cm_is_complete(&self) -> bool {
        self.cm.as_ref().is_some_and(CaptainsModeDraft::is_complete)
    }

    /// Claims captain for `target` on behalf of `sender`.
    pub fn cm_set_captain(&mut self, sender: SlotId, target: SlotId) -> bool {
        self.cm
            .as_mut()
            .is_some_and(|cm| cm.set_captain(sender, target))
    }

    /// Bans `hero` on behalf of `sender` (must be the active banning team's captain).
    pub fn cm_ban(&mut self, sender: SlotId, hero: HeroId) -> bool {
        self.cm.as_mut().is_some_and(|cm| cm.ban(sender, hero))
    }

    /// Draft-picks `hero` on behalf of `sender` (must be the active picking team's captain).
    pub fn cm_pick(&mut self, sender: SlotId, hero: HeroId) -> bool {
        self.cm.as_mut().is_some_and(|cm| cm.pick(sender, hero))
    }

    /// Advances the Captains Mode phase/reserve clock by `delta_ms` milliseconds.
    /// Returns `true` if a phase transition or auto-action occurred.
    pub fn advance_cm(&mut self, delta_ms: u32) -> bool {
        let Some(cm) = self.cm.as_mut() else {
            return false;
        };
        let changed = cm.advance(delta_ms);
        if changed || cm.is_complete() {
            self.sync_cm_roster();
        }
        changed
    }

    fn sync_cm_roster(&mut self) {
        let Some(cm) = self.cm.as_ref() else {
            return;
        };
        for seat in &mut self.roster.seats {
            if let Some(hero) = cm.assigned_hero(seat.slot) {
                seat.hero = Some(hero);
                seat.pick_locked = true;
                seat.ready = true;
            }
        }
    }

    /// The same public lobby message a network seat would read during selection.
    pub fn state(&self, elapsed_ms: u32) -> ServerMsg {
        let pick_ms = rules::PICK_SECS as u32 * 1000;
        let pick = if let Some(cm) = &self.cm {
            match cm.state() {
                Some(state) => PickPhase::CaptainsMode(state),
                None => PickPhase::Tactical { left_ms: 0 },
            }
        } else if self.roster.all_locked_in() {
            PickPhase::Tactical { left_ms: 0 }
        } else if elapsed_ms >= pick_ms {
            PickPhase::Late {
                left_ms: (pick_ms + rules::PICK_PENALTY_SECS as u32 * 1000)
                    .saturating_sub(elapsed_ms),
            }
        } else {
            PickPhase::Selecting {
                left_ms: pick_ms - elapsed_ms,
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
        if let Some(cm) = self.cm.as_mut() {
            if cm.assign_hero(slot, hero) {
                self.sync_cm_roster();
                return true;
            }
            return false;
        }
        dotaoss_core::hero_def(hero).is_some()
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
            rules: dotaoss_core::rules_for(self.map, self.rules),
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
