//! What Hoodwink's effects do to stats.

use super::data::{
    HOODWINK_ACORN_SHOT_V as ACORN_SHOT, HOODWINK_DECOY_V as DECOY,
    HOODWINK_HUNTERS_BOOMERANG_V as HUNTERS_BOOMERANG, HOODWINK_SCURRY_V as SCURRY,
    HOODWINK_SHARPSHOOTER_V as SHARPSHOOTER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Acorn Shot's slow.
pub fn acorn_shot_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&ACORN_SHOT.slow) as i16)),
        ..StatDelta::ZERO
    })
}

/// Hunter's Boomerang mark slow.
pub fn boomerang_mark(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&HUNTERS_BOOMERANG.slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// Scurry's haste.
pub fn scurry_active(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SCURRY.movement_speed_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// The haste Decoy gives Hoodwink while she is invisible.
pub fn decoy_invis(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&DECOY.movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// Sharpshooter's slow.
pub fn sharpshooter_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&SHARPSHOOTER.slow_move_pct) as i16)),
        ..StatDelta::ZERO
    })
}
