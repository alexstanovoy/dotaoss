//! What Hoodwink's effects do to stats.

use super::data::{
    HOODWINK_ACORN_SHOT_V as ACORN_SHOT, HOODWINK_DECOY_V as DECOY, HOODWINK_SCURRY_V as SCURRY,
    HOODWINK_SHARPSHOOTER_V as SHARPSHOOTER,
};
use crate::{EffectStat, Laying, StatDelta};

/// Acorn Shot's slow.
pub fn acorn_shot_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&ACORN_SHOT.slow) as i16),
        ..StatDelta::ZERO
    })
}

/// Scurry's haste.
pub fn scurry_active(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&SCURRY.movement_speed_pct) as i16,
        ..StatDelta::ZERO
    })
}

/// The haste Decoy gives Hoodwink while she is invisible.
pub fn decoy_invis(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&DECOY.movement_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// Sharpshooter's slow.
pub fn sharpshooter_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&SHARPSHOOTER.slow_move_pct) as i16),
        ..StatDelta::ZERO
    })
}
