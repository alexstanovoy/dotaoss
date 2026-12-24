//! Io (`npc_dota_hero_wisp`), Dota 7.42.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/wisp_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Angle, EffectId, HeroId};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, EffectDef, HeroDef, TargetFilter, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_wisp.rs"));

#[cfg(test)]
mod tests {
    use super::spirit_turn_brads;

    /// Live Dota 7.42a (build 7029) turns 1 to 5 Spirits by 6.4865, 5.4795, 5.0847, 4.7431 and
    /// 4.4444 degrees a tick.
    #[test]
    fn spirits_turn_in_1850_ms_alone_and_170_ms_slower_for_each_of_them_together() {
        for (alive, turn_ms) in [(1, 1_850), (2, 2_190), (3, 2_360), (4, 2_530), (5, 2_700)] {
            let brads_a_second = 65_536 * 1_000 / turn_ms;
            assert_eq!(
                u32::from(spirit_turn_brads(alive)),
                brads_a_second / crate::rules::TICKS_PER_SECOND,
                "{alive} Spirits"
            );
        }
    }
}
