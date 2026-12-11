//! What Chaos Knight's effects do to stats.

use super::data::CHAOS_KNIGHT_REALITY_RIFT_V as REALITY_RIFT;
use crate::{EffectStat, Laying, StatDelta};

/// Reality Rift's cut of armor.
pub fn reality_rift_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: -(laying.int(&REALITY_RIFT.armor_reduction) * 10)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}
