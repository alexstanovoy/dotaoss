//! What Treant Protector's effects do to stats.

use super::data::{
    TREANT_LIVING_ARMOR_V as LIVING_ARMOR, TREANT_NATURES_GRASP_V as NATURES_GRASP,
    TREANT_NATURES_GUISE_V as NATURES_GUISE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

/// The slow the vines of Nature's Grasp lay.
pub fn natures_grasp(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&NATURES_GRASP.movement_slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// The health regeneration Living Armor gives.
pub fn living_armor(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.int(&LIVING_ARMOR.heal_per_second) * 10) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// The speed Nature's Guise gives beside a tree.
pub fn natures_guise(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&NATURES_GUISE.movement_bonus) as i16),
        ..StatDelta::ZERO
    })
}
