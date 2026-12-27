//! Deterministic local lobby delegating all draft rules directly onto [`crate::Match`].

use dotaoss_core::{CaptainsModeConfig, CaptainsModeDraft, Catalogue, DOTA_ID, HEROES, rules};
use dotaoss_proto::{
    CaptainsModeState, DraftAction, HeroId, LobbySlot, MapId, Role, RulePreset, ServerMsg, SlotId,
    Team, TickMode,
};

use super::{LocalError, LocalMatch, LocalMessage};
use crate::chat::SeatChat;
use crate::draft::{
    ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS, AllPickTimings, CmTimings, DraftSeat,
};
use crate::game::{MatchConfig, MatchSecrets, OrderDelay};
use crate::session::{DraftSetup, Match, MatchCommand, MatchSetup};

/// A fully seated local bot lobby backed directly by [`Match`]. Full Dota slots are
/// Radiant 0–4 and Dire 5–9; Solo Mid has one slot per side.
pub struct LocalLobby {
    game: Match,
    names: Vec<String>,
    same_heroes: bool,
    elapsed_ms: u32,
    stepped_ticks: u32,
}

impl LocalLobby {
    pub fn new_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        map: MapId,
        rules: RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, LocalError> {
        Self::new_inner(kits, map, rules, seed, same_heroes, None)
    }

    /// Like [`LocalLobby::new`], with an explicit Captains Mode configuration
    /// (for deterministic side choice or custom phase timers in tests).
    pub fn with_cm_config_with(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        map: MapId,
        seed: u64,
        cm_config: CaptainsModeConfig,
    ) -> Result<Self, LocalError> {
        Self::new_inner(
            kits,
            map,
            RulePreset::CaptainsMode,
            seed,
            false,
            Some(cm_config),
        )
    }

    fn new_inner(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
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
        let total = 2 * seats_per_side;
        let seats: Vec<DraftSeat> = (0..total)
            .map(|i| {
                let team = if i < seats_per_side {
                    Team::Radiant
                } else {
                    Team::Dire
                };
                DraftSeat::bot(
                    SlotId::new(i).expect("local lobby seat count fits MAX_SEATS"),
                    team,
                )
            })
            .collect();
        let names = (0..total).map(|i| format!("arena{i}")).collect();
        let same_heroes = if rules == RulePreset::CaptainsMode {
            false
        } else {
            same_heroes
        };
        let draft = if rules == RulePreset::CaptainsMode {
            DraftSetup::CaptainsMode(CmTimings {
                seats,
                allowed_heroes: None,
                config: cm_config,
                strategy_ticks: 0,
            })
        } else {
            DraftSetup::AllPick(AllPickTimings {
                seats,
                allowed_heroes: None,
                same_heroes,
                forced_hero: None,
                default_hero: None,
                select_ticks: ALL_PICK_SELECT_TICKS,
                penalty_ticks: ALL_PICK_PENALTY_TICKS,
                strategy_ticks: 0,
            })
        };
        let setup = MatchSetup {
            map,
            rules: dotaoss_core::rules_for(map, rules),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 0,
            draft,
            delays: vec![OrderDelay::NONE],
            starting_gold_lost: Vec::new(),
            neutral_items: MatchConfig::default_neutral_items(map, rules),
            catalogue: Catalogue::FULL,
            sandbox: None,
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let secrets = MatchSecrets::seeded(seed);
        let game = Match::new_with(kits, &setup, &secrets)
            .map_err(|err| config_error(&err.to_string()))?;
        Ok(Self {
            game,
            names,
            same_heroes,
            elapsed_ms: 0,
            stepped_ticks: 0,
        })
    }

    /// Whether this lobby runs a Captains Mode draft.
    pub fn is_captains_mode(&self) -> bool {
        self.game.cm_draft().is_some()
    }

    /// Reference to the underlying Captains Mode draft state machine, when active or completed.
    pub fn cm_draft(&self) -> Option<&CaptainsModeDraft> {
        self.game.cm_draft()
    }

    /// Current Captains Mode wire state while the draft or hero assignment is active.
    pub fn cm_state(&self) -> Option<CaptainsModeState> {
        self.game.cm_draft().and_then(CaptainsModeDraft::state)
    }

    /// Whether the Captains Mode draft and hero assignment have finished.
    pub fn cm_is_complete(&self) -> bool {
        self.game
            .cm_draft()
            .is_some_and(CaptainsModeDraft::is_complete)
    }

    /// Claims captain for `target` on behalf of `sender`.
    pub fn cm_set_captain(&mut self, sender: SlotId, target: SlotId) -> bool {
        let Some(target) = target.seat() else {
            return false;
        };
        self.game
            .submit(
                sender,
                0,
                None,
                MatchCommand::Draft(DraftAction::SetCaptain(target)),
            )
            .is_ok()
    }

    /// Bans `hero` on behalf of `sender` (must be the active banning team's captain).
    pub fn cm_ban(&mut self, sender: SlotId, hero: HeroId) -> bool {
        self.game
            .submit(sender, 0, None, MatchCommand::Draft(DraftAction::Ban(hero)))
            .is_ok()
    }

    /// Draft-picks `hero` on behalf of `sender` (must be the active picking team's captain).
    pub fn cm_pick(&mut self, sender: SlotId, hero: HeroId) -> bool {
        self.game
            .submit(
                sender,
                0,
                None,
                MatchCommand::Draft(DraftAction::Draft(hero)),
            )
            .is_ok()
    }

    /// Steps the wrapped [`Match`]'s draft clock up to `elapsed_ms` milliseconds.
    /// Returns `true` if a structural phase/turn/pick transition occurred.
    fn step_to_ms(&mut self, elapsed_ms: u32) -> bool {
        let target_ticks = ((u64::from(elapsed_ms) * u64::from(rules::TICKS_PER_SECOND)) / 1000)
            .min(u64::from(u32::MAX)) as u32;
        let phase_before = self.game.draft_pick_phase();
        let hash_before = self.game.draft_hash();
        while self.stepped_ticks < target_ticks && !self.game.draft_pending_start() {
            let _ = self.game.step_draft_tick();
            self.stepped_ticks = self.stepped_ticks.saturating_add(1);
        }
        let phase_after = self.game.draft_pick_phase();
        self.game.draft_hash() != hash_before
            || core::mem::discriminant(&phase_before) != core::mem::discriminant(&phase_after)
    }

    /// Advances the Captains Mode phase/reserve clock by `delta_ms` milliseconds by stepping the
    /// wrapped [`Match`]'s own draft clock. Returns `true` if a phase transition or auto-action
    /// occurred.
    pub fn advance_cm(&mut self, delta_ms: u32) -> bool {
        self.elapsed_ms = self.elapsed_ms.saturating_add(delta_ms);
        self.step_to_ms(self.elapsed_ms)
    }

    /// The same public lobby message a network seat would read during selection, advancing the
    /// wrapped [`Match`]'s All Pick draft clock to `elapsed_ms` so displayed phase and rules
    /// never diverge.
    pub fn state(&mut self, elapsed_ms: u32) -> ServerMsg {
        if !self.is_captains_mode() && elapsed_ms > self.elapsed_ms {
            self.elapsed_ms = elapsed_ms;
            let _ = self.step_to_ms(elapsed_ms);
        }
        let pick = self.game.draft_pick_phase();
        let slots = self
            .game
            .info()
            .picks
            .iter()
            .zip(&self.names)
            .map(|(entry, name)| {
                let (hero, ready) = self
                    .game
                    .draft_seat_state(entry.slot)
                    .unwrap_or((None, false));
                LobbySlot {
                    slot: entry.slot,
                    team: entry.team,
                    name: name.clone(),
                    role: Some(Role::Bot),
                    hero,
                    ready,
                }
            })
            .collect();
        ServerMsg::LobbyState {
            slots,
            heroes: (0..HEROES.len() as u16).map(HeroId).collect(),
            same_heroes: self.same_heroes,
            pick: Box::new(pick),
        }
    }

    /// Applies the server's pick and ready messages for one local seat.
    pub fn pick_and_ready(&mut self, slot: SlotId, hero: HeroId) -> bool {
        if self.is_captains_mode() {
            return self
                .game
                .submit(
                    slot,
                    0,
                    None,
                    MatchCommand::Draft(DraftAction::PickHero(hero)),
                )
                .is_ok();
        }
        if self
            .game
            .submit(
                slot,
                0,
                None,
                MatchCommand::Draft(DraftAction::PickHero(hero)),
            )
            .is_err()
        {
            return false;
        }
        // A late-window pick auto-readies the seat and may immediately complete the draft.
        if self.game.draft_pending_start()
            || self
                .game
                .draft_seat_state(slot)
                .is_some_and(|(_, ready)| ready)
        {
            return true;
        }
        self.game
            .submit(
                slot,
                0,
                None,
                MatchCommand::Draft(DraftAction::SetReady(true)),
            )
            .is_ok()
    }

    /// Starts lockstep once every seat is ready. Bot-only lobbies skip the tactical wait.
    pub fn start(mut self) -> Result<(LocalMatch, Vec<Vec<LocalMessage>>), LocalError> {
        if !self.game.spawn_if_pending() {
            return Err(config_error(
                "local lobby must lock in every seat before the match",
            ));
        }
        Ok(LocalMatch::from_spawned(self.game, false))
    }
}

fn config_error(message: &str) -> LocalError {
    LocalError::Config {
        message: message.to_owned(),
    }
}
