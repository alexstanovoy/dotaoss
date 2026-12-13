//! What Doom's effects do to stats.

use super::data::DOOM_BRINGER_SCORCHED_EARTH_V as SCORCHED_EARTH;
use crate::{EffectStat, Laying, StatDelta};

/// Scorched Earth's haste and health regeneration, rounded to tenths.
pub fn scorched_earth(laying: &Laying<'_>) -> EffectStat {
    let regen_milli = laying.value(&SCORCHED_EARTH.bonus_health_regen).0;
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&SCORCHED_EARTH.bonus_movement_speed_pct) as i16,
        hp_regen_tenths: ((regen_milli + 50) / 100) as i16,
        ..StatDelta::ZERO
    })
}
