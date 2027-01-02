//! Chen (`npc_dota_hero_chen`), Dota 7.42a.

pub use dotaoss_data::heroes::chen as data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data,
    unit_from_hero_data,
};

include!("definition.rs");

/// First free HUD slot from the fourth onward (`ZEALOT_BUTTON_SLOT`) where Chen's convert
/// places its Zealot button (`chen_anoint` / `chen_martyrdom`).
#[must_use]
pub fn zealot_button_slot(hud: &[Option<u8>]) -> Option<usize> {
    let start = dotaoss_data::measured::ZEALOT_BUTTON_SLOT;
    (start..hud.len()).find(|&at| hud[at].is_none())
}

#[cfg(test)]
mod zealot_slot_tests {
    use super::zealot_button_slot;

    #[test]
    fn picks_first_free_slot_from_fourth_onward() {
        assert_eq!(zealot_button_slot(&[None; 6]), Some(3));
        assert_eq!(
            zealot_button_slot(&[Some(0), None, None, Some(1), None, Some(2)]),
            Some(4)
        );
        assert_eq!(zealot_button_slot(&[Some(0); 6]), None);
    }
}
