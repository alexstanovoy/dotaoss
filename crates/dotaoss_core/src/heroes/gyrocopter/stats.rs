//! What Gyrocopter's effects do to stats.

use super::data::GYROCOPTER_CALL_DOWN_V as CALL_DOWN;
use crate::{Buff, EffectStat, Laying, Stat};

/// Call Down's slow.
pub fn call_down_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[(Stat::MovePct, -laying.int(&CALL_DOWN.slow))])
}

/// [`call_down_slow_buff`] as a recording re-derives it.
pub fn call_down_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&call_down_slow_buff(laying))
}
