//! What Anti-Mage's effects do to stats.

use super::data::ANTIMAGE_PERSECTUR_V as PERSECUTOR;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Persecutor's slow: none on a wearer above its mana threshold, and from its least at the
/// threshold to its most on a wearer with no mana left.
pub fn persecutor_slow(laying: &Laying<'_>) -> EffectStat {
    let (mana, most) = laying.wearer_mana;
    let threshold = i64::from(most.raw) * i64::from(laying.int(&PERSECUTOR.mana_threshold)) / 100;
    if threshold <= 0 || i64::from(mana.raw) >= threshold {
        return EffectStat::ZERO;
    }
    let least = i64::from(laying.value(&PERSECUTOR.move_slow_min).0);
    let utmost = i64::from(laying.value(&PERSECUTOR.move_slow_max).0);
    let below = threshold - i64::from(mana.raw).max(0);
    let slow = ((least + (utmost - least) * below / threshold) / 1000) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        ..StatDelta::ZERO
    })
}
