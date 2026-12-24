//! What Weaver's effects do to stats.

use super::data::{
    WEAVER_SHUKUCHI_V as SHUKUCHI, WEAVER_THE_SWARM_V as THE_SWARM,
    WEAVER_THREADS_OF_FATE_V as THREADS_OF_FATE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The speed Shukuchi gives.
pub fn shukuchi(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: laying.int(&SHUKUCHI.speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow a thread of fate lays on the hero it holds.
pub fn shukuchi_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&THREADS_OF_FATE.slow_percent) as i16)),
        ..StatDelta::ZERO
    })
}

/// The armor one bite of a swarm beetle takes, per stack: the tenths its beetle kept as it was
/// sent, else the script's.
pub fn swarm_debuff(laying: &Laying<'_>) -> EffectStat {
    let tenths = laying
        .kept(0)
        .unwrap_or(laying.value(&THE_SWARM.armor_reduction).0 / 100);
    EffectStat::of(
        StatDelta {
            armor_tenths: -(tenths as i16),
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}
