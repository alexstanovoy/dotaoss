//! What Batrider's effects do to stats.

use super::data::{
    BATRIDER_FIREFLY_V as FIREFLY, BATRIDER_FLAMEBREAK_V as FLAMEBREAK,
    BATRIDER_STICKY_NAPALM_V as STICKY_NAPALM,
};
use crate::effect_stat::share;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

/// Sticky Napalm's slow, a share a stack.
pub fn sticky_napalm(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            move_speed_bp: percent_to_bp(
                -(laying.int(&STICKY_NAPALM.movement_speed_pct).max(0) as i16),
            ),
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// Flamebreak's burn slow.
pub fn flamebreak_burn(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&FLAMEBREAK.slow).max(0) as i16)),
        ..StatDelta::ZERO
    })
}

/// Firefly's haste, which grows from nothing to its most over Firefly's lifetime. It keeps its
/// most.
pub fn firefly(laying: &Laying<'_>) -> EffectStat {
    let most_bp = percent_to_bp(stat_points(
        laying.kept_or(0, &FIREFLY.movement_speed_pct_total),
    ));
    let (elapsed, lifetime) = laying.age;
    let move_speed_bp = if lifetime == 0 {
        most_bp
    } else {
        share(most_bp, elapsed, lifetime)
    };
    EffectStat::of(StatDelta {
        move_speed_bp,
        ..StatDelta::ZERO
    })
}
