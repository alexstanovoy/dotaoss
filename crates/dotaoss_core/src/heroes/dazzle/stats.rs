//! What Dazzle's effects do to stats.

use super::data::{
    DAZZLE_INNATE_WEAVE_V as INNATE_WEAVE, DAZZLE_POISON_TOUCH_V as POISON_TOUCH,
    DAZZLE_SHALLOW_GRAVE_V as SHALLOW_GRAVE,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

effect_forms! {
    /// Weave on an enemy of Dazzle's, whose armor it cuts, or on an ally, whose armor it raises.
    WeaveForm {
        Enemy,
        Ally,
    }
}

/// Weave's armor, a share a stack: raised on allies, cut on enemies.
pub fn innate_weave_armor(laying: &Laying<'_>) -> EffectStat {
    let armor_tenths = (laying.value(&INNATE_WEAVE.armor_change).0 / 100) as i16;
    EffectStat::of(
        StatDelta {
            armor_tenths: match laying.form::<WeaveForm>() {
                WeaveForm::Enemy => -armor_tenths,
                WeaveForm::Ally => armor_tenths,
            },
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// Poison Touch's slow.
pub fn poison_touch(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&POISON_TOUCH.slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Shallow Grave's heal amplification: a share for every tenth of its health the wearer
/// misses, which the laying holds as its stacks.
pub fn shallow_grave(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        heal_amp_pct: stat_points(laying.stacked(laying.int(&SHALLOW_GRAVE.heal_amplify))),
        ..StatDelta::ZERO
    })
}
