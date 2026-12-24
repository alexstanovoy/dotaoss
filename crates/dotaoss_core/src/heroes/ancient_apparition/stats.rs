//! What Ancient Apparition's effects do to stats.

use super::data::{
    ANCIENT_APPARITION_BONE_CHILL_V as BONE_CHILL,
    ANCIENT_APPARITION_CHILLING_TOUCH_V as CHILLING_TOUCH,
    ANCIENT_APPARITION_COLD_FEET_V as COLD_FEET, ANCIENT_APPARITION_ICE_VORTEX_V as ICE_VORTEX,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Chilling Touch's slow.
pub fn chilling_touch_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&CHILLING_TOUCH.slow).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// Ice Vortex's slow and cut of magic resistance.
pub fn ice_vortex(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying.int(&ICE_VORTEX.movement_speed_pct).clamp(-100, 0) as i16
        ),
        magic_resist_pct: laying.int(&ICE_VORTEX.spell_resist_pct).clamp(-100, 0) as i16,
        ..StatDelta::ZERO
    })
}

/// Bone Chill's slow, which only a talent gives, a share a stack.
pub fn bone_chill(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&BONE_CHILL.movement_slow_pct) * i32::from(laying.stacks);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(slow.clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// Cold Feet's slow.
pub fn cold_feet(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&COLD_FEET.movement_slow).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}
