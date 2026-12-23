//! What Enchantress's effects do to stats.

use super::data::{
    ENCHANTRESS_ENCHANT_V as ENCHANT, ENCHANTRESS_LITTLE_FRIENDS_V as LITTLE_FRIENDS,
    ENCHANTRESS_NATURES_ATTENDANTS_V as NATURES_ATTENDANTS,
    ENCHANTRESS_UNTOUCHABLE_V as UNTOUCHABLE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

const WHOLE_POINTS: std::ops::RangeInclusive<i32> = (i16::MIN as i32)..=(i16::MAX as i32);

/// Enchant's slow of a hero.
pub fn enchant_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&ENCHANT.slow_movement_speed).abs() as i16)),
        ..StatDelta::ZERO
    })
}

/// What a dominated creep gains: damage, armor and attack speed.
pub fn enchant_dominate(laying: &Laying<'_>) -> EffectStat {
    let clamped = |value: i32| value.clamp(*WHOLE_POINTS.start(), *WHOLE_POINTS.end()) as i16;
    EffectStat::of(StatDelta {
        damage: clamped(laying.int(&ENCHANT.enchant_damage) + laying.int(&ENCHANT.bonus_damage)),
        armor_tenths: clamped(laying.int(&ENCHANT.bonus_armor) * 10),
        attack_speed: clamped(laying.int(&ENCHANT.bonus_attackspeed)),
        ..StatDelta::ZERO
    })
}

/// Nature's Attendants' haste.
pub fn natures_attendants(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: laying.int(&NATURES_ATTENDANTS.movespeed) as i16,
        ..StatDelta::ZERO
    })
}

/// The frenzy Little Friends gives the creeps it sends.
pub fn little_friends(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&LITTLE_FRIENDS.bonus_attack_speed) as i16,
        move_speed_bp: percent_to_bp(laying.int(&LITTLE_FRIENDS.bonus_move_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// Untouchable's slow of an attacker's attack speed.
pub fn untouchable_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: -(laying.int(&UNTOUCHABLE.slow_attack_speed).abs() as i16),
        ..StatDelta::ZERO
    })
}
