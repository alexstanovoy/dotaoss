//! What Disruptor's effects do to stats.

use super::data::DISRUPTOR_THUNDER_STRIKE_V as THUNDER_STRIKE;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Thunder Strike's slow of move and attack speed.
pub fn thunder_strike_slow(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&THUNDER_STRIKE.slow_amount).clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        attack_speed: -slow,
        ..StatDelta::ZERO
    })
}
