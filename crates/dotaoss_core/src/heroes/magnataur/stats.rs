//! What Magnus's effects do to stats.

use super::data::{
    MAGNATAUR_EMPOWER_V as EMPOWER, MAGNATAUR_HORN_TOSS_V as HORN_TOSS,
    MAGNATAUR_REVERSE_POLARITY_V as REVERSE_POLARITY, MAGNATAUR_SHOCKWAVE_V as SHOCKWAVE,
    MAGNATAUR_SKEWER_V as SKEWER,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Shockwave's slow.
pub fn shockwave_slow(laying: &Laying<'_>) -> EffectStat {
    slow(laying.int(&SHOCKWAVE.movement_slow))
}

/// Skewer's slow.
pub fn skewer_slow(laying: &Laying<'_>) -> EffectStat {
    slow(laying.int(&SKEWER.slow_pct))
}

/// Horn Toss's slow.
pub fn horn_toss_slow(laying: &Laying<'_>) -> EffectStat {
    slow(laying.int(&HORN_TOSS.horn_toss_slow_pct))
}

fn slow(percent: i32) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(percent.clamp(0, 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// Empower's bonus damage.
pub fn empower(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_pct: laying
            .int(&EMPOWER.bonus_damage_pct)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// What one enemy hero Reverse Polarity caught gives Magnus in every attribute.
pub fn reverse_polarity_stats(laying: &Laying<'_>) -> EffectStat {
    let points = laying
        .int(&REVERSE_POLARITY.stats_per_stack)
        .clamp(0, i32::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        str_tenths: points.saturating_mul(10),
        agi_tenths: points.saturating_mul(10),
        int_tenths: points.saturating_mul(10),
        ..StatDelta::ZERO
    })
}
