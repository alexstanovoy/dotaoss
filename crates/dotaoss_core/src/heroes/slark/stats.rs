//! What Slark's effects do to stats.

use super::data::{SLARK_ESSENCE_SHIFT_V as ESSENCE_SHIFT, SLARK_SHADOW_DANCE_V as SHADOW_DANCE};
use crate::{EffectStat, Laying, StatDelta};

/// The agility every Essence Shift stack takes (the laying's stacks).
pub fn essence_shift_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            agi_tenths: -(laying.int(&ESSENCE_SHIFT.stat_loss) * 10) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The attack speed a talent gives Shadow Dance.
pub fn shadow_dance(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&SHADOW_DANCE.attack_speed).max(0) as i16,
        ..StatDelta::ZERO
    })
}
