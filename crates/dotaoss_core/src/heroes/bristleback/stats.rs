//! What Bristleback's effects do to stats.

use super::data::{
    BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK, BRISTLEBACK_VISCOUS_NASAL_GOO_V as NASAL_GOO,
    BRISTLEBACK_WARPATH_V as WARPATH,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Viscous Nasal Goo's cut of armor and move speed: base plus per-stack share.
pub fn viscous_nasal_goo(laying: &Laying<'_>) -> EffectStat {
    if laying.stacks == 0 {
        return EffectStat::ZERO;
    }
    let base_armor = laying.int(&NASAL_GOO.base_armor).saturating_mul(10);
    let per_armor = laying.int(&NASAL_GOO.armor_per_stack).saturating_mul(10);
    let total_armor = base_armor.saturating_add(per_armor.saturating_mul(i32::from(laying.stacks)));
    let base_slow = laying.int(&NASAL_GOO.base_move_slow);
    let per_slow = laying.int(&NASAL_GOO.move_slow_per_stack);
    let total_slow = base_slow.saturating_add(per_slow.saturating_mul(i32::from(laying.stacks)));
    EffectStat::of(StatDelta {
        armor_tenths: crate::stat_points(total_armor.saturating_neg()),
        move_speed_bp: total_slow.saturating_neg().saturating_mul(100),
        ..StatDelta::ZERO
    })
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
