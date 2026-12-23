//! What Spectre's effects do to stats.

use super::data::{
    SPECTRE_HAUNT_V as HAUNT, SPECTRE_SHADOW_STEP_V as SHADOW_STEP,
    SPECTRE_SPECTRAL_DAGGER_V as SPECTRAL_DAGGER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of the fear Haunt's Scepter lays.
pub fn haunt_fear(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&HAUNT.fear_movespeed_slow).clamp(0, 100) as i16),
        ),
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
        move_speed_bp: percent_to_bp(trail_speed(laying)),
        ..StatDelta::ZERO
    })
}

/// The slow the trail of a Spectral Dagger lays on the enemies on it.
pub fn spectral_dagger_path(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-trail_speed(laying)),
        ..StatDelta::ZERO
    })
}

/// The speed a Shadow Step illusion runs with besides the free pathing it has.
pub fn shadow_step_illusion(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SHADOW_STEP.bonus_move_speed_illusion_pct) as i16),
        ..StatDelta::ZERO
    })
}
