//! What Bane's effects do to stats.

use super::data::BANE_ENFEEBLE_V as ENFEEBLE;
use crate::{EffectStat, Laying, StatDelta};

/// Enfeeble's cut of all the damage its victim's attacks deal.
pub fn enfeeble(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        outgoing_damage_pct: -(laying.int(&ENFEEBLE.damage_reduction).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}
