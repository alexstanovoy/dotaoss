//! What Omniknight's effects do to stats.

use super::data::{
    OMNIKNIGHT_DEGEN_AURA_V as DEGEN_AURA, OMNIKNIGHT_GUARDIAN_ANGEL_V as GUARDIAN_ANGEL,
    OMNIKNIGHT_HAMMER_OF_PURITY_V as HAMMER_OF_PURITY, OMNIKNIGHT_MARTYR_V as REPEL,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// The magic resistance and health regeneration Repel gives.
pub fn repel(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&REPEL.magic_resist) as i16,
        hp_regen_hundredths: tenths_to_hundredths((laying.int(&REPEL.base_hpregen) * 10) as i16),
        ..StatDelta::ZERO
    })
}

/// Hammer of Purity's slow.
pub fn hammer_of_purity_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&HAMMER_OF_PURITY.movement_slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The healing and regeneration Guardian Angel amplifies.
pub fn guardian_angel(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        heal_amp_pct: laying.int(&GUARDIAN_ANGEL.heal_and_regen_amp) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow of Degen Aura.
pub fn degen_aura_effect(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&DEGEN_AURA.speed_bonus) as i16)),
        ..StatDelta::ZERO
    })
}
