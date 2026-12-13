//! What Rubick's effects do to stats.

use super::data::{RUBICK_ARCANE_SUPREMACY_V as ARCANE_SUPREMACY, RUBICK_FADE_BOLT_V as FADE_BOLT};
use crate::{EffectStat, Laying, StatDelta};

/// The damage and spell amplification Fade Bolt cuts from whoever it hits.
pub fn fade_bolt_debuff(laying: &Laying<'_>) -> EffectStat {
    let reduction = laying.int(&FADE_BOLT.damage_reduction) as i16;
    EffectStat::of(StatDelta {
        outgoing_damage_pct: -reduction,
        spell_amp_pct: -reduction,
        ..StatDelta::ZERO
    })
}

/// The cast range and spell amplification Arcane Supremacy gives.
pub fn arcane_supremacy(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        cast_range: laying.int(&ARCANE_SUPREMACY.cast_range) as i16,
        spell_amp_pct: laying.int(&ARCANE_SUPREMACY.spell_amp) as i16,
        ..StatDelta::ZERO
    })
}
