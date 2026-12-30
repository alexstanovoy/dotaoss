//! What Bloodseeker's effects do to stats.

use super::data::{BLOODSEEKER_BLOODRAGE_V as BLOODRAGE, BLOODSEEKER_THIRST_V as THIRST};
use crate::{EffectStat, Laying, StatDelta};

/// Bloodrage's attack speed and spell amplification.
pub fn bloodrage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying
            .int(&BLOODRAGE.attack_speed)
            .clamp(0, i32::from(i16::MAX)) as i16,
        spell_amp_pct: laying
            .int(&BLOODRAGE.spell_amp)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// Thirst's haste: proportional to the missing-health percentage stacks gathered from wounded enemies.
pub fn thirst_speed(laying: &Laying<'_>) -> EffectStat {
    let min_pct = laying.int(&THIRST.min_bonus_pct);
    let max_pct = laying.int(&THIRST.max_bonus_pct);
    let span = (min_pct - max_pct).max(1);
    let bonus_bp = laying.int(&THIRST.bonus_movement_speed) * 100;
    EffectStat::of(StatDelta {
        move_speed_bp: (i64::from(bonus_bp) * i64::from(laying.stacks) / i64::from(span)) as i32,
        ..StatDelta::ZERO
    })
}
