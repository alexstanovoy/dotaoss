//! What Lion's effects do to stats.

use super::data::{LION_FINGER_OF_DEATH_V as FINGER_OF_DEATH, LION_MANA_DRAIN_V as MANA_DRAIN};
use crate::{EffectStat, Laying, StatDelta};

/// The magic resistance Mana Drain gives Lion with his Shard while he drains.
pub fn mana_drain_immunity(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&MANA_DRAIN.magic_resist).clamp(0, 100) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed Finger of Death's fist gives.
pub fn finger_punch(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: laying.int(&FINGER_OF_DEATH.punch_bonus_movespeed) as i16,
        ..StatDelta::ZERO
    })
}
