//! Night Stalker (`npc_dota_hero_night_stalker`) abilities: Void, Crippling Fear,
//! Midnight Feast, Hunter in the Night (innate), and Dark Ascension.

use dotaoss_core::ability_def;
use dotaoss_proto::AbilityId;

use dotaoss_core::heroes::night_stalker::data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V;

/// Void night-time ministun duration (0.1s = 3 ticks).
pub const VOID_NIGHT_MINISTUN_TICKS: u32 = 3;

/// Resets basic ability cooldowns for a hero holding Hunter in the Night with Aghanim's Scepter
/// upon scoring a hero kill (Dota 7.42a).
pub fn reset_scepter_basic_cooldowns(book: &mut crate::game::AbilityBook, scepter: bool) {
    let has_hunter = book
        .slots
        .iter()
        .any(|s| s.id == AbilityId::HUNTER_IN_THE_NIGHT && s.level > 0);
    if !has_hunter {
        return;
    }
    let resets = NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V
        .reset_cooldowns
        .value
        .talented(0, |key| {
            (scepter && key == "special_bonus_scepter") || book.has_talent_key(key)
        })
        .int()
        > 0;
    if !resets {
        return;
    }
    for state in &mut book.slots {
        if state.id != AbilityId::CEASELESS_DIRGE
            && ability_def(dotaoss_core::learn_group(state.id)).is_some_and(|def| !def.ultimate)
        {
            state.cooldown = 0;
        }
    }
}
