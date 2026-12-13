//! What Naga Siren's effects do to stats.

use super::data::NAGA_SIREN_RIP_TIDE_V as RIP_TIDE;
use crate::{EffectStat, Laying, StatDelta};

/// The armor Rip Tide takes off.
pub fn rip_tide(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: (laying.value(&RIP_TIDE.armor_reduction).0 / 100) as i16,
        ..StatDelta::ZERO
    })
}
