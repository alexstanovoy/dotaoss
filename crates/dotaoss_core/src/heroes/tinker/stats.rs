//! What Tinker's effects do to stats.

use super::data::{TINKER_LASER_V as LASER, TINKER_WARP_GRENADE_V as WARP_GRENADE};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The chance to miss a Laser gives.
pub fn laser_blind(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        evasion_pct: -(laying.int(&LASER.miss_rate) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow of a Warp Flare.
pub fn warp_grenade(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&WARP_GRENADE.movement_slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}
