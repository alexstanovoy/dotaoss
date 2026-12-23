//! What Huskar's effects do to stats.

use super::data::HUSKAR_LIFE_BREAK_V as LIFE_BREAK;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The magic resistance Life Break's leap gives Huskar while it lasts.
pub fn life_break_charge(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&LIFE_BREAK.immunity_resist).clamp(0, 100) as i16,
        ..StatDelta::ZERO
    })
}

/// Life Break's slow of move and attack speed.
pub fn life_break_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&LIFE_BREAK.movespeed).abs().clamp(0, 100) as i16),
        ),
        attack_speed: -(laying.int(&LIFE_BREAK.attack_speed).abs().clamp(0, 500) as i16),
        ..StatDelta::ZERO
    })
}
