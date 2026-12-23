//! What Grimstroke's effects do to stats.

use super::data::{
    GRIMSTROKE_DARK_ARTISTRY_V as DARK_ARTISTRY, GRIMSTROKE_DARK_PORTRAIT_V as DARK_PORTRAIT,
    GRIMSTROKE_SPIRIT_WALK_V as SPIRIT_WALK,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Stroke of Fate's slow.
pub fn stroke_of_fate_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&DARK_ARTISTRY.movement_slow_pct).abs() as i16)),
        ..StatDelta::ZERO
    })
}

/// Ink Swell's haste.
pub fn ink_swell_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SPIRIT_WALK.movespeed_bonus_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// A Dark Portrait image's haste and magic resistance.
pub fn dark_portrait_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&DARK_PORTRAIT.images_movespeed_bonus) as i16),
        magic_resist_pct: laying.int(&DARK_PORTRAIT.immunity_resist) as i16,
        ..StatDelta::ZERO
    })
}
