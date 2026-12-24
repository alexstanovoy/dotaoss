//! What Pudge's effects do to stats.

use super::data::PUDGE_ROT_V as ROT;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Rot's slow of whoever it reaches but Pudge.
pub fn rot(laying: &Laying<'_>) -> EffectStat {
    if laying.on_caster {
        return EffectStat::ZERO;
    }
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&ROT.rot_slow) as i16),
        ..StatDelta::ZERO
    })
}
