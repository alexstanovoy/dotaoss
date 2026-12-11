//! What Bloodseeker's effects do to stats.

use super::data::BLOODSEEKER_BLOODRAGE_V as BLOODRAGE;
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

/// Thirst's haste: a percent a stack, gathered from the wounded enemy heroes and the hastes
/// that linger after them.
pub fn thirst_speed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.stacks.min(i16::MAX as u16) as i16,
        ..StatDelta::ZERO
    })
}
