//! What Sand King's effects do to stats.

use super::data::{
    SANDKING_EPICENTER_V as EPICENTER, SANDKING_SAND_STORM_V as SAND_STORM,
    SANDKING_SCORPION_STRIKE_V as SCORPION_STRIKE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of a Scorpion Strike.
pub fn scorpion_strike_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&SCORPION_STRIKE.strike_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The slow and the chance to miss a Sand Storm gives whoever stands in it.
pub fn sand_storm_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&SAND_STORM.sand_storm_slow).clamp(0, 100) as i16),
        ),
        evasion_pct: -(laying.int(&SAND_STORM.blind_pct).clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attacks an Epicenter pulse lays.
pub fn epicenter_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&EPICENTER.epicenter_slow) as i16),
        attack_speed: laying.int(&EPICENTER.epicenter_slow_as) as i16,
        ..StatDelta::ZERO
    })
}
