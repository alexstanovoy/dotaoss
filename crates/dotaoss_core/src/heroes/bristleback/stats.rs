//! What Bristleback's effects do to stats.

use super::data::{
    BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK, BRISTLEBACK_VISCOUS_NASAL_GOO_V as NASAL_GOO,
    BRISTLEBACK_WARPATH_V as WARPATH,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Viscous Nasal Goo's cut of armor and move speed, a share a stack.
pub fn viscous_nasal_goo(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            armor_tenths: -(laying.int(&NASAL_GOO.armor_per_stack) * 10) as i16,
            move_speed_bp: percent_to_bp(-(laying.int(&NASAL_GOO.move_slow_per_stack) as i16)),
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// Bristleback's move speed while it fires its barrage.
pub fn bristleback_active(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&BRISTLEBACK.activation_movement_speed_pct)
                .clamp(-100, 100) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// Warpath's damage and move speed, a share a stack: the move speed in basis points, so rank
/// two's half percent survives.
pub fn warpath(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            damage: laying.int(&WARPATH.damage_per_stack) as i16,
            move_speed_bp: laying.value(&WARPATH.move_speed_per_stack).0 / 10,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}
