//! What Nature's Prophet's effects do to stats.

use super::data::FURION_CURSE_OF_THE_FOREST_V as CURSE_OF_THE_FOREST;
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Curse of the Forest laid by Nature's Prophet's own attack, or by a treant's.
    CurseForm {
        Prophet,
        Treant,
    }
}

/// Curse of the Forest's slow.
pub fn curse_of_the_forest(laying: &Laying<'_>) -> EffectStat {
    let slow = match laying.form::<CurseForm>() {
        CurseForm::Prophet => &CURSE_OF_THE_FOREST.slow,
        CurseForm::Treant => &CURSE_OF_THE_FOREST.treant_slow,
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(slow) as i16)),
        ..StatDelta::ZERO
    })
}
