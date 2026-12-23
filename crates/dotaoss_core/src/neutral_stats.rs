//! What the effects neutral creep abilities lay do to the stats of their wearer: the tables of
//! those effects, which read the typed numbers of the ability's script
//! ([`neutral_data`](crate::neutral_data)) at the ability's level.

use crate::neutral_data::{HARPY_SCOUT_TAKE_OFF_V, OGRE_MAGI_FROST_ARMOR_V};
use crate::{EffectStat, Laying, NeutralAbility, StatDelta, percent_to_bp};

/// A Harpy Scout flying: its movement speed falls.
pub fn harpy_take_off(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::TakeOff);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(HARPY_SCOUT_TAKE_OFF_V.move_speed_penalty.at(level).trunc() as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The slow an Ogre Magi's Ice Armor lays on whoever strikes its bearer: movement and attack
/// speed, each by the script's own (negative) number.
pub fn ogre_frost_armor_slow(laying: &Laying<'_>) -> EffectStat {
    let level = laying.neutral_level(NeutralAbility::IceArmor);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            OGRE_MAGI_FROST_ARMOR_V.movespeed_slow.at(level).trunc() as i16
        ),
        attack_speed: OGRE_MAGI_FROST_ARMOR_V.attackspeed_slow.at(level).trunc() as i16,
        ..StatDelta::ZERO
    })
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::EffectId;

    use crate::neutral_data::{HARPY_SCOUT_TAKE_OFF_V, OGRE_MAGI_FROST_ARMOR_V};
    use crate::{Laying, NeutralAbility, effect_stat};

    #[test]
    fn take_off_slows_by_the_scripts_penalty_of_the_level() {
        for level in 1..=4u8 {
            let laying = Laying::unbonused(0).with_neutral(NeutralAbility::TakeOff, level);
            let stat = effect_stat(EffectId::HARPY_TAKE_OFF, &laying).expect("a table");
            assert_eq!(
                i32::from(stat.delta.move_speed_pct()),
                -HARPY_SCOUT_TAKE_OFF_V
                    .move_speed_penalty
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
                OGRE_MAGI_FROST_ARMOR_V.movespeed_slow.at(at).int(),
                "level {level}"
            );
            assert_eq!(
                i32::from(stat.delta.attack_speed),
                OGRE_MAGI_FROST_ARMOR_V.attackspeed_slow.at(at).int(),
                "level {level}"
            );
        }
    }
}
