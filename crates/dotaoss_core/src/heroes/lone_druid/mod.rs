//! Lone Druid (`npc_dota_hero_lone_druid`) and his Spirit Bear, Dota 7.42a.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/lone_druid_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, Attributes, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, AbilityValue as V, Behavior as B, BlockTiming, Bonus, BonusRef,
    Dec as D, EffectDef, Growth, HeroDef, Lv, Ms, UnitDef, ability_from_data, unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_lone_druid.rs"));

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StatTalent, stat_talent};

    /// Each of the bear's five generic talents is a stat the derive step adds.
    #[test]
    fn the_bears_generic_talents_resolve_to_their_stats() {
        let generic = [
            (0, StatTalent::MagicResistance(10)),
            (1, StatTalent::MovementSpeed(15)),
            (2, StatTalent::Armor(4)),
            (4, StatTalent::Hp(500)),
            (5, StatTalent::AttackDamage(30)),
        ];
        for (slot, stat) in generic {
            assert_eq!(stat_talent(SPIRIT_BEAR_TALENTS[slot]), Some(stat), "{slot}");
        }
    }

    /// Each of the bear's three unique talents is a bonus of a value of the bear's own rows.
    #[test]
    fn the_bears_unique_talents_are_read_by_its_own_values() {
        let named = |key: &str, row: &AbilityData| {
            row.values
                .iter()
                .any(|value| value.bonuses.iter().any(|(bonus, _)| *bonus == key))
        };
        let rows = [
            &LONE_DRUID_SPIRIT_BEAR_RETURN,
            &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
        ];
        for slot in [3, 6, 7] {
            let key = SPIRIT_BEAR_TALENTS[slot];
            assert!(stat_talent(key).is_none(), "{key}");
            assert!(rows.iter().any(|row| named(key, row)), "{key}");
        }
        let demolish = LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS.bonus;
        assert_eq!(demolish, [BonusRef::talent(7, SPIRIT_BEAR_TALENTS[7])]);
        let entangled = LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS.bonus;
        assert_eq!(entangled, [BonusRef::talent(6, SPIRIT_BEAR_TALENTS[6])]);
    }

    /// The bear's tree holds none of the druid's talents.
    #[test]
    fn the_bears_tree_shares_no_talent_with_the_druids() {
        let druid = &data::NPC_DOTA_HERO_LONE_DRUID.talents;
        assert!(SPIRIT_BEAR_TALENTS.iter().all(|key| !druid.contains(key)));
    }
}
