//! Deterministic host-tick draft (All Pick, Captains Mode, Ability Draft),
//! pause, leave/abandon, and same-tick ordered inventory suites for `dotaoss_world::Match`.

mod ability_draft;
mod all_pick;
mod captains_mode;
mod ordered_inventory;
mod parity;
mod pause_leave;

use dotaoss_core::{Catalogue, DOTA_ID, map_of, preset_rules};
use dotaoss_proto::{MatchRules, RulePreset, SlotId, TickMode};
use dotaoss_testkit::draft_match::{
    DraftSetup, Match, MatchCommand, MatchSetup, SeatChat, SubmitError,
};

pub(crate) fn rules(preset: RulePreset) -> MatchRules {
    preset_rules(map_of(DOTA_ID), preset)
}

pub(crate) fn base_setup(preset: RulePreset, draft: DraftSetup) -> MatchSetup {
    MatchSetup {
        map: DOTA_ID,
        rules: rules(preset),
        mode: TickMode::Realtime,
        ack_timeout_ticks: 30,
        draft,
        delays: Vec::new(),
        starting_gold_lost: Vec::new(),
        neutral_items: false,
        catalogue: Catalogue::FULL,
        sandbox: None,
        chat: SeatChat::All,
        disconnect_grace_ticks: None,
    }
}

pub(crate) fn submit(m: &mut Match, slot: SlotId, cmd: MatchCommand) -> Result<(), SubmitError> {
    m.submit(slot, 0, None, cmd)
}
