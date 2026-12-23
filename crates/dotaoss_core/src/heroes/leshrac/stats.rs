//! What Leshrac's effects do to stats.

use super::data::{
    LESHRAC_GREATER_LIGHTNING_STORM_V as GREATER_LIGHTNING_STORM,
    LESHRAC_LIGHTNING_STORM_V as LIGHTNING_STORM, LESHRAC_PULSE_NOVA_V as PULSE_NOVA,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Lightning Storm's slow.
pub fn lightning_storm_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&LIGHTNING_STORM.movespeed_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Nihilism's haste for Leshrac.
pub fn nihilism(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&GREATER_LIGHTNING_STORM.self_movement_speed_bonus_pct)
                .clamp(-100, 100) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// The share of the damage Pulse Nova lets Leshrac resist.
pub fn pulse_nova(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(
            -(laying.int(&PULSE_NOVA.damage_resistance).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}
