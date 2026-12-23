//! What Tiny's effects do to stats.

use super::data::TINY_GROW_V as GROW;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of movement and attacks the landing of a tossed or thrown victim lays.
pub fn grow_land_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&GROW.land_movement_slow) as i16)),
        attack_speed: -(laying.int(&GROW.land_attack_slow) as i16),
        ..StatDelta::ZERO
    })
}
