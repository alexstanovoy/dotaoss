//! What Ancient Apparition's effects do to stats.

use super::data::ANCIENT_APPARITION_CHILLING_TOUCH_V as CHILLING_TOUCH;
use crate::{EffectStat, Laying, StatDelta};

/// Chilling Touch's slow.
pub fn chilling_touch_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&CHILLING_TOUCH.slow).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}
