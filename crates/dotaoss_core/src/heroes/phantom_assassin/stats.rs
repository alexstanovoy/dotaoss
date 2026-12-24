//! What Phantom Assassin's effects do to stats.

use super::data::{
    PHANTOM_ASSASSIN_BLUR_V as BLUR, PHANTOM_ASSASSIN_PHANTOM_STRIKE_V as PHANTOM_STRIKE,
    PHANTOM_ASSASSIN_STIFLING_DAGGER_V as STIFLING_DAGGER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Stifling Dagger's slow.
pub fn stifling_dagger_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&STIFLING_DAGGER.move_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed Phantom Strike gives.
pub fn phantom_strike(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&PHANTOM_STRIKE.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed Blur gives while it is on.
pub fn blur_active(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: laying.value(&BLUR.active_movespeed_bonus).hundredths(),
        ..StatDelta::ZERO
    })
}
