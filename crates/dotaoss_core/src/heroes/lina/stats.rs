//! What Lina's effects do to stats.

use super::data::LINA_FLAME_CLOAK_V as FLAME_CLOAK;
use crate::{EffectStat, Laying, StatDelta};

/// Flame Cloak's magic resistance and spell amplification.
pub fn flame_cloak(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&FLAME_CLOAK.magic_resistance) as i16,
        spell_amp_pct: laying.int(&FLAME_CLOAK.spell_amp) as i16,
        ..StatDelta::ZERO
    })
}
