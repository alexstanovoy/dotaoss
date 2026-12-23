//! What Snapfire's effects do to stats.

use super::data::{
    SNAPFIRE_LIL_SHREDDER_V as LIL_SHREDDER, SNAPFIRE_MORTIMER_KISSES_V as MORTIMER_KISSES,
    SNAPFIRE_SCATTERBLAST_V as SCATTERBLAST, SNAPFIRE_SPIT_CREEP_V as SPIT_CREEP,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, Lv, StatDelta, percent_to_bp};

effect_forms! {
    /// A Scatterblast on a target at its far range, or point blank, where the slow is stronger.
    ScatterblastForm {
        Far,
        PointBlank,
    }
}

effect_forms! {
    /// The burning ground of the magma Mortimer Kisses lobs, or of the spit of a creep Snapfire
    /// swallowed.
    MagmaBurnForm {
        Kisses,
        Spit,
    }
}

/// The slow of movement and attacks Scatterblast lays.
pub fn scatterblast_slow(laying: &Laying<'_>) -> EffectStat {
    let scale = 100
        + match laying.form::<ScatterblastForm>() {
            ScatterblastForm::Far => 0,
            ScatterblastForm::PointBlank => {
                laying.int(&SCATTERBLAST.point_blank_debuff_duration_pct)
            }
        };
    let slow = |value: &Lv, most| (laying.int(value) * scale / 100).clamp(0, most) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow(&SCATTERBLAST.movement_slow_pct, 100)),
        attack_speed: -slow(&SCATTERBLAST.attack_slow_pct, 500),
        ..StatDelta::ZERO
    })
}

/// The attack speed and range Lil' Shredder gives.
pub fn lil_shredder_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&LIL_SHREDDER.attack_speed_bonus).clamp(0, 1000) as i16,
        attack_range: laying.int(&LIL_SHREDDER.attack_range_bonus).clamp(0, 2000) as i16,
        ..StatDelta::ZERO
    })
}

/// The armor every Lil' Shredder stack takes (the laying's stacks).
pub fn lil_shredder_debuff(laying: &Laying<'_>) -> EffectStat {
    let armor_milli = laying.value(&LIL_SHREDDER.armor_reduction_per_attack).0;
    EffectStat::of(
        StatDelta {
            armor_tenths: -((armor_milli + 50) / 100).clamp(0, 100) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The slow of the ground that burns.
pub fn magma_burn_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = match laying.form::<MagmaBurnForm>() {
        MagmaBurnForm::Kisses => &MORTIMER_KISSES.move_slow_pct,
        MagmaBurnForm::Spit => &SPIT_CREEP.move_slow_pct,
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(slow).clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}
