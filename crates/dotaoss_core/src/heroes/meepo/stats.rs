//! What Meepo's effects do to stats.

use super::data::{
    MEEPO_FLING_RELEASE_V as FLING_RELEASE, MEEPO_GEOMANCY_V as GEOMANCY,
    MEEPO_PETRIFY_V as PETRIFY,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Dig's continuous health regeneration: `hp_restore` percent of maximum health over `duration`.
pub fn petrify(laying: &Laying<'_>) -> EffectStat {
    let restore_milli = i64::from(laying.value(&PETRIFY.hp_restore).0);
    let duration_milli = i64::from(laying.value(&PETRIFY.duration).0).max(1);
    // `hp_regen_pct` is in basis points of max health per second (100 = 1%/s):
    // 50% over 4s = 12.5%/s = 1250 bp/s.
    let bp_per_second = (restore_milli * 100 / duration_milli).clamp(0, i64::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        hp_regen_pct: bp_per_second,
        ..StatDelta::ZERO
    })
}

/// The slow of the ground a Fling lands on.
pub fn fling_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&FLING_RELEASE.movement_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Geomancy's slow of what a Meepo standing in water strikes.
pub fn geostrike_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&GEOMANCY.water_move_slow) as i16)),
        ..StatDelta::ZERO
    })
}
