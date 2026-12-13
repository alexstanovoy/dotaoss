//! Lich (`npc_dota_hero_lich`) at Dota 7.42's numbers.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, OBSERVER_WARD,
    QUARTERS_A_PIP, TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_lich.rs"));

#[cfg(test)]
#[test]
fn ice_spire_rewards_and_vision_follow_its_unit_row() {
    let row = crate::unit_data::LICH_ICE_SPIRE_UNIT;
    for (field, actual) in [
        ("VisionDaytimeRange", ICE_SPIRE_UNIT.day_vision),
        ("VisionNighttimeRange", ICE_SPIRE_UNIT.night_vision),
        ("BountyGoldMin", ICE_SPIRE_UNIT.bounty_gold.min),
        ("BountyGoldMax", ICE_SPIRE_UNIT.bounty_gold.max),
        ("BountyXP", ICE_SPIRE_UNIT.bounty_xp),
    ] {
        assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
    }
}
