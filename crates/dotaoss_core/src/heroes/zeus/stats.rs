//! What Zeus's effects do to stats.

use super::data::{
    ZUUS_HEAVENLY_JUMP_V as HEAVENLY_JUMP, ZUUS_LIGHTNING_HANDS_V as LIGHTNING_HANDS,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of movement and attacks Heavenly Jump's bolts lay.
pub fn static_field_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&HEAVENLY_JUMP.move_slow).clamp(0, 100) as i16)),
        attack_speed: -(laying.int(&HEAVENLY_JUMP.aspd_slow).clamp(0, 1000) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed Lightning Hands gives.
pub fn lightning_hands(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&LIGHTNING_HANDS.attack_speed_bonus) as i16,
        ..StatDelta::ZERO
    })
}
