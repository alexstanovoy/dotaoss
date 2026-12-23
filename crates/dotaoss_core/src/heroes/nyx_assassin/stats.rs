//! What Nyx Assassin's effects do to stats.

use super::data::{NYX_ASSASSIN_BURROW_V as BURROW, NYX_ASSASSIN_VENDETTA_V as VENDETTA};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The share of the damage a burrowed Nyx does not take.
pub fn burrow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(
            -(laying.int(&BURROW.damage_reduction).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Vendetta's haste and attack range.
pub fn vendetta(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&VENDETTA.movement_speed).clamp(0, 100) as i16),
        attack_range: laying
            .int(&VENDETTA.attack_range_bonus)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// The haste the Shard adds to Vendetta.
pub fn vendetta_fast(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&VENDETTA.free_pathing_movement_speed_bonus)
                .clamp(0, i32::from(i16::MAX)) as i16,
        ),
        ..StatDelta::ZERO
    })
}
