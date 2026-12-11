//! What Spectre's effects do to stats.

use super::data::{
    SPECTRE_HAUNT_V as HAUNT, SPECTRE_SHADOW_STEP_V as SHADOW_STEP,
    SPECTRE_SPECTRAL_DAGGER_V as SPECTRAL_DAGGER,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta};

effect_forms! {
    /// The free pathing a Spectral Dagger's trail gives, or the one a Shadow Step illusion has,
    /// which runs faster besides.
    FreePathingForm {
        Trail,
        ShadowStepIllusion,
    }
}

/// The slow of the fear Haunt's Scepter lays.
pub fn haunt_fear(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&HAUNT.fear_movespeed_slow).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// The speed a Spectral Dagger's trail gives, as the trail kept it (else as the caster has it).
fn trail_speed(laying: &Laying<'_>) -> i16 {
    laying
        .kept_or(0, &SPECTRAL_DAGGER.bonus_movespeed)
        .clamp(0, 100) as i16
}

/// The speed the trail of a Spectral Dagger gives whoever of its caster's walks it.
pub fn spectral_dagger_haste(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: trail_speed(laying),
        ..StatDelta::ZERO
    })
}

/// The slow the trail of a Spectral Dagger lays on the enemies on it.
pub fn spectral_dagger_path(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -trail_speed(laying),
        ..StatDelta::ZERO
    })
}

/// The speed that comes with a unit's free pathing: none on a trail, a Shadow Step illusion's
/// own on an illusion.
pub fn spectral_dagger_free_pathing(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: match laying.form::<FreePathingForm>() {
            FreePathingForm::Trail => 0,
            FreePathingForm::ShadowStepIllusion => {
                laying.int(&SHADOW_STEP.bonus_move_speed_illusion_pct) as i16
            }
        },
        ..StatDelta::ZERO
    })
}
