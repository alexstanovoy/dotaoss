//! What Slark's effects do to stats.

use super::data::SLARK_ESSENCE_SHIFT_V as ESSENCE_SHIFT;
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
