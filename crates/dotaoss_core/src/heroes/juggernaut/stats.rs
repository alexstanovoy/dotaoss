//! What Juggernaut's effects do to stats.

use super::data::{
    JUGGERNAUT_BLADE_FURY_V as BLADE_FURY, JUGGERNAUT_BLADEFORM_V as BLADEFORM,
    JUGGERNAUT_HEALING_WARD_V as HEALING_WARD, JUGGERNAUT_OMNI_SLASH_V as OMNI_SLASH,
};
use dotaoss_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// What Bladeform's stacks give: haste, and a share of the wearer's base agility that grows
/// with its level, which the script gives as the share of every stack. Laying a single stack
/// gives the change of one; the lingering stacks hold the sum.
pub fn bladeform(laying: &Laying<'_>) -> EffectStat {
    let stacks = i32::from(laying.stacks);
    let share_milli = laying.value(&BLADEFORM.agi_bonus_pct_per_stack).0 * stacks;
    EffectStat {
        delta: StatDelta {
            move_speed_bp: percent_to_bp(
                (laying.int(&BLADEFORM.movement_speed_pct_per_stack) * stacks)
                    .clamp(0, i32::from(i16::MAX)) as i16,
            ),
            ..StatDelta::ZERO
        },
        agility: laying.wearer_base_agility * Fixed::from_ratio(share_milli, 100_000),
        ..EffectStat::ZERO
    }
}

/// The share of its health, in tenths of a percent, a healing ward gives each ally it covers
/// every second.
pub fn healing_ward_heal(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_pct: (laying.value(&HEALING_WARD.healing_ward_heal_amount).0 / 10) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed a talent gives Blade Fury, and the magic resistance of whoever spins.
pub fn blade_fury(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: laying.int(&BLADE_FURY.bonus_movespeed) as i16,
        magic_resist_pct: laying.int(&BLADE_FURY.immunity_resist) as i16,
        ..StatDelta::ZERO
    })
}

/// The damage and attack speed Omnislash strikes with.
pub fn omnislash(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage: laying.int(&OMNI_SLASH.bonus_damage) as i16,
        attack_speed: laying.int(&OMNI_SLASH.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}
