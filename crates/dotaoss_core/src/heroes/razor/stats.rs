//! What Razor's effects do to stats.

use super::data::{RAZOR_EYE_OF_THE_STORM_V as EYE, RAZOR_STORM_SURGE_V as STORM_SURGE};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Storm Surge's movement speed slow.
pub fn storm_surge_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&STORM_SURGE.strike_move_slow_pct).abs().min(100);
    EffectStat::of(StatDelta {
        move_speed_bp: -percent_to_bp(slow as i16),
        ..StatDelta::ZERO
    })
}

/// Eye of the Storm's stacking armor reduction.
pub fn eye_of_the_storm_armor(laying: &Laying<'_>) -> EffectStat {
    let per_stack = laying.int(&EYE.armor_reduction).abs() * 10;
    let stacks = i32::from(laying.stacks);
    EffectStat::of(StatDelta {
        armor_tenths: -(per_stack * stacks).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}
