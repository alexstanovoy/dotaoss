//! Elder Titan (`npc_dota_hero_elder_titan`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/elder_titan_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, DamageKind, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Bonus, BonusRef as R, Dec as D, EffectDef, HeroDef,
    Lv, Ms, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_elder_titan.rs"));
