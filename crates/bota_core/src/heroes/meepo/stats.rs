//! What Meepo's effects do to stats.

use super::data::{MEEPO_FLING_RELEASE_V as FLING_RELEASE, MEEPO_GEOMANCY_V as GEOMANCY};
use crate::{EffectStat, Laying, StatDelta};

/// The slow of the ground a Fling lands on.
pub fn fling_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&FLING_RELEASE.movement_slow) as i16,
        ..StatDelta::ZERO
    })
}

/// Geomancy's slow of what a Meepo standing in water strikes.
pub fn geostrike_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&GEOMANCY.water_move_slow) as i16),
        ..StatDelta::ZERO
    })
}
