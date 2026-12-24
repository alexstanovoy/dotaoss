//! What Axe's effects do to stats.

use super::data::{
    AXE_BATTLE_HUNGER_V as BATTLE_HUNGER, AXE_BERSERKERS_CALL_V as CALL,
    AXE_CULLING_BLADE_V as CULLING_BLADE,
};
use super::formulas::{culling_blade_armor_bonus, one_man_army_strength};
use crate::{Buff, EffectStat, Laying, Stat, StatDelta, percent_to_bp};

/// The armor one hero culled is worth for good, at the rank of the blade that culled it.
pub fn culling_blade_permanent(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: culling_blade_armor_bonus(laying.rank),
        ..StatDelta::ZERO
    })
}

/// The Strength One Man Army gives as a share of its wearer's armor, whole for as long as it is on
/// him: Dota 7.42a (build 7029) keeps it whole through the linger after an ally comes near.
pub fn one_man_army(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        strength: one_man_army_strength(laying.wearer_armor),
        ..EffectStat::ZERO
    }
}

/// The armor Berserker's Call gives Axe.
pub fn berserkers_call_armor_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(Stat::Armor, laying.int(&CALL.bonus_armor))])
}

/// [`berserkers_call_armor_buff`] as a recording re-derives it.
pub fn berserkers_call_armor(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&berserkers_call_armor_buff(laying))
}

/// The talent's haste for every unit that hungers (the laying's stacks).
pub fn battle_hunger_self_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(
        Stat::MovePct,
        i32::from(laying.stacks) * laying.int(&BATTLE_HUNGER.speed_bonus),
    )])
}

/// [`battle_hunger_self_buff`] as a recording re-derives it.
pub fn battle_hunger_self(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&battle_hunger_self_buff(laying))
}

/// What a hero's culling gives Axe and his allies.
pub fn culling_blade_boost_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::Armor, laying.int(&CULLING_BLADE.armor_bonus)),
        (Stat::MovePct, laying.int(&CULLING_BLADE.speed_bonus)),
    ])
}

/// [`culling_blade_boost_buff`] as a recording re-derives it.
pub fn culling_blade_boost(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&culling_blade_boost_buff(laying))
}

/// Battle Hunger's slow, which holds while its victim faces away from Axe.
pub fn battle_hunger(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&BATTLE_HUNGER.slow) as i16)),
        ..StatDelta::ZERO
    })
}
