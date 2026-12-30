//! What Doom's effects do to stats.

use super::data::DOOM_BRINGER_SCORCHED_EARTH_V as SCORCHED_EARTH;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Scorched Earth's haste and health regeneration, preserving hundredths precision.
pub fn scorched_earth(laying: &Laying<'_>) -> EffectStat {
    let regen_milli = laying.value(&SCORCHED_EARTH.bonus_health_regen).0;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SCORCHED_EARTH.bonus_movement_speed_pct) as i16),
        hp_regen_hundredths: (regen_milli + 5) / 10,
        ..StatDelta::ZERO
    })
}
