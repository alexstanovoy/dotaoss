//! Kez (`npc_dota_hero_kez`), Dota 7.42a.
//!
//! Two disciplines share the four HUD slots 0, 1, 2 and 5: the Katana and the Sai. Switch
//! Discipline stays at slot 3 and trades them. Each Katana ability is learned together with its
//! Sai counterpart and shares its cooldown.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/kez_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_kez.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_discipline_ability_has_one_counterpart_in_the_same_slot() {
        for (katana, sai) in KATANA.iter().zip(&SAI) {
            assert_eq!(counterpart(*katana), Some(*sai));
            assert_eq!(counterpart(*sai), Some(*katana));
            assert_eq!(crate::learn_group(*sai), *katana);
        }
        assert_eq!(counterpart(AbilityId::SWITCH_DISCIPLINE), None);
    }

    #[test]
    fn the_sai_abilities_are_hidden_until_their_discipline_is_held() {
        for sai in SAI {
            assert!(crate::ability_def(sai).expect("registered").hidden);
        }
        for katana in KATANA {
            assert!(!crate::ability_def(katana).expect("registered").hidden);
        }
    }
}
