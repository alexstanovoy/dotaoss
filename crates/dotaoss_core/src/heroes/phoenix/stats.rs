//! What Phoenix's effects do to stats.

use super::data::{
    PHOENIX_ICARUS_DIVE_V as ICARUS_DIVE, PHOENIX_LAUNCH_FIRE_SPIRIT_V as FIRE_SPIRIT,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow the burn of Icarus Dive lays.
pub fn icarus_dive_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&ICARUS_DIVE.slow_movement_speed_pct).abs() as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The slow of attacks the burn of Fire Spirits lays.
pub fn fire_spirit_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&FIRE_SPIRIT.attackspeed_slow) as i16,
        ..StatDelta::ZERO
    })
}
