//! What the effects neutral creep abilities lay do to the stats of their wearer: the tables of
//! those effects, which read the numbers of the ability's script
//! ([`neutral_data`](crate::neutral_data)) at the ability's level.

use crate::ability_neutral::{ICE_ARMOR_ATTACK_SLOW, ICE_ARMOR_MOVE_SLOW};
use crate::neutral_data::HARPY_SCOUT_TAKE_OFF;
use crate::{EffectStat, Laying, NeutralAbility, ScriptValue, StatDelta, percent_to_bp};

/// The movement speed Take Off costs, in percent, by level.
const TAKE_OFF_MOVE_PENALTY: ScriptValue =
    ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("move_speed_penalty"));

/// A Harpy Scout flying: its movement speed falls.
pub fn harpy_take_off(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::TakeOff);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(TAKE_OFF_MOVE_PENALTY.at(level).trunc() as i16)),
        ..StatDelta::ZERO
    })
}

/// The slow an Ogre Magi's Ice Armor lays on whoever strikes its bearer: movement and attack
/// speed, each by the script's own (negative) number.
pub fn ogre_frost_armor_slow(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::IceArmor);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(ICE_ARMOR_MOVE_SLOW.at(level).trunc() as i16),
        attack_speed: ICE_ARMOR_ATTACK_SLOW.at(level).trunc() as i16,
        ..StatDelta::ZERO
    })
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::EffectId;

    use crate::neutral_data::{HARPY_SCOUT_TAKE_OFF, OGRE_MAGI_FROST_ARMOR};
    use crate::{Laying, NeutralAbility, ScriptValue, effect_stat};

    #[test]
    fn take_off_slows_by_the_scripts_penalty_of_the_level() {
        for level in 1..=4u8 {
            let laying = Laying::unbonused(0).with_neutral(NeutralAbility::TakeOff, level);
            let stat = effect_stat(EffectId::HARPY_TAKE_OFF, &laying).expect("a table");
            assert_eq!(
                i32::from(stat.delta.move_speed_pct()),
                -ScriptValue::of(HARPY_SCOUT_TAKE_OFF.value("move_speed_penalty"))
                    .at(usize::from(level))
                    .int(),
                "level {level}"
            );
        }
    }

    #[test]
    fn ice_armors_slow_is_the_scripts_number_of_the_level() {
        for level in 1..=4u8 {
            let laying = Laying::unbonused(0).with_neutral(NeutralAbility::IceArmor, level);
            let stat = effect_stat(EffectId::OGRE_MAGI_FROST_ARMOR_SLOW, &laying).expect("a table");
            let at = usize::from(level);
            assert_eq!(
                i32::from(stat.delta.move_speed_pct()),
                ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("movespeed_slow"))
                    .at(at)
                    .int(),
                "level {level}"
            );
            assert_eq!(
                i32::from(stat.delta.attack_speed),
                ScriptValue::of(OGRE_MAGI_FROST_ARMOR.value("attackspeed_slow"))
                    .at(at)
                    .int(),
                "level {level}"
            );
        }
    }
}
