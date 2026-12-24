//! What Queen of Pain's effects do to stats.

use super::data::QUEENOFPAIN_SHADOW_STRIKE_V as SHADOW_STRIKE;
use super::formulas::shadow_strike_slow_bp;
use crate::{EffectStat, Laying, StatDelta};

/// Shadow Strike's slow at the effect's age: whole for its first second, then less every second.
pub fn shadow_strike(laying: &Laying<'_>) -> EffectStat {
    let whole = laying.int(&SHADOW_STRIKE.movement_slow).abs().min(100);
    let (elapsed, lifetime) = laying.age;
    EffectStat::of(StatDelta {
        move_speed_bp: -shadow_strike_slow_bp(whole, lifetime.saturating_sub(elapsed), lifetime),
        ..StatDelta::ZERO
    })
}
