//! What Batrider's effects do to stats.

use super::data::{
    BATRIDER_FIREFLY_V as FIREFLY, BATRIDER_FLAMEBREAK_V as FLAMEBREAK,
    BATRIDER_STICKY_NAPALM_V as STICKY_NAPALM,
};
use crate::{EffectStat, Laying, StatDelta};

/// Sticky Napalm's slow, a share a stack.
pub fn sticky_napalm(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            move_speed_pct: -(laying.int(&STICKY_NAPALM.movement_speed_pct).max(0) as i16),
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// Flamebreak's burn slow.
pub fn flamebreak_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&FLAMEBREAK.slow).max(0) as i16),
        ..StatDelta::ZERO
    })
}

/// Firefly's haste at its full strength.
pub fn firefly(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&FIREFLY.movement_speed_pct_total) as i16,
        ..StatDelta::ZERO
    })
}
