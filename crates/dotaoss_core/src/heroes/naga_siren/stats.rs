//! What Naga Siren's effects do to stats.

use super::data::{NAGA_SIREN_EELSKIN_V as EELSKIN, NAGA_SIREN_RIP_TIDE_V as RIP_TIDE};
use crate::{EffectStat, Laying, StatDelta};

/// The evasion Eelskin grants for each nearby Naga Siren (`laying.stacks`).
pub fn eelskin(laying: &Laying<'_>) -> EffectStat {
    let per_naga = (laying.value(&EELSKIN.evasion_per_naga).0 / 1000).clamp(0, 100) as i16;
    EffectStat::of(
        StatDelta {
            evasion_pct: per_naga,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The armor Rip Tide takes off.
pub fn rip_tide(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: (laying.value(&RIP_TIDE.armor_reduction).0 / 100) as i16,
        ..StatDelta::ZERO
    })
}
