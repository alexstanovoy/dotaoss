//! What Arc Warden's effects do to stats.

use super::data::ARC_WARDEN_RUNIC_INFUSION_V as RUNIC_INFUSION;
use crate::{EffectStat, Laying, StatDelta};

/// Runic Infusion's attributes, gathered a stack a rune.
pub fn runic_infusion_stacks(laying: &Laying<'_>) -> EffectStat {
    let each = i64::from(
        laying
            .value(&RUNIC_INFUSION.all_attribute_bonus_per_stack)
            .0,
    );
    let tenths = (i64::from(laying.stacks) * each / 100).clamp(0, i64::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        str_tenths: tenths,
        agi_tenths: tenths,
        int_tenths: tenths,
        ..StatDelta::ZERO
    })
}
