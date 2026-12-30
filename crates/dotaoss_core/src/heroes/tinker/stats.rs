//! What Tinker's effects do to stats.

use super::data::{
    TINKER_LASER_V as LASER, TINKER_MARCH_OF_THE_MACHINES_V as MARCH_OF_THE_MACHINES,
    TINKER_WARP_GRENADE_V as WARP_GRENADE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The chance to miss a Laser gives.
pub fn laser_blind(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        evasion_pct: -(laying.int(&LASER.miss_rate) as i16),
        ..StatDelta::ZERO
    })
}

/// The maximum health reduction Scepter Shrink Ray gives per stack.
pub fn shrink_ray(_laying: &Laying<'_>) -> EffectStat {
    let cut = LASER
        .scepter_reduction_pct
        .value
        .talented(0, |k| k == "special_bonus_scepter")
        .int();
    EffectStat {
        max_hp_pct: -(cut.clamp(0, i32::from(i16::MAX)) as i16),
        ..EffectStat::ZERO
    }
}

/// The health regeneration Scepter Repair Bots give.
pub fn repair_bots(_laying: &Laying<'_>) -> EffectStat {
    let heal = MARCH_OF_THE_MACHINES
        .heal_per_second
        .value
        .talented(0, |k| k == "special_bonus_scepter")
        .int();
    EffectStat::of(StatDelta {
        hp_regen_hundredths: heal.saturating_mul(100),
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
