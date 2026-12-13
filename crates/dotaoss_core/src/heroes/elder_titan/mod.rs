//! Elder Titan (`npc_dota_hero_elder_titan`), Dota 7.42.

pub mod data;
pub mod stats;

use dotaoss_proto::{AbilityId, DamageKind, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Bonus, BonusRef as R, Dec as D, EffectDef, HeroDef,
    Lv, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_elder_titan.rs"));

#[cfg(test)]
#[test]
fn astral_spirit_base_fields_follow_its_unit_row() {
    let row = ASTRAL_SPIRIT;
    for (field, actual) in [
        ("StatusHealth", ASTRAL_SPIRIT_UNIT.max_hp),
        ("MovementSpeed", ASTRAL_SPIRIT_UNIT.move_speed),
        ("VisionDaytimeRange", ASTRAL_SPIRIT_UNIT.day_vision),
        ("VisionNighttimeRange", ASTRAL_SPIRIT_UNIT.night_vision),
    ] {
        assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
    }
}
