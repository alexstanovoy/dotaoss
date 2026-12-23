//! What Centaur's effects do to stats.

use super::data::{
    CENTAUR_DOUBLE_EDGE_V as DOUBLE_EDGE, CENTAUR_MOUNT_V as MOUNT, CENTAUR_STAMPEDE_V as STAMPEDE,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Hitch a Ride's passenger, who reaches farther if it attacks in melee.
    CartForm {
        RangedPassenger,
        MeleePassenger,
    }
}

/// The Shard's Double Edge strength: a share of the wearer's strength a stack.
pub fn double_edge_buff(laying: &Laying<'_>) -> EffectStat {
    let base = i64::from(laying.wearer_strength_tenths.max(0));
    let share = i64::from(laying.int(&DOUBLE_EDGE.shard_str_pct));
    EffectStat::of(
        StatDelta {
            str_tenths: (base * share / 100).clamp(1, i64::from(i16::MAX)) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The Shard's Double Edge slow on the enemy heroes struck.
pub fn double_edge_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&DOUBLE_EDGE.shard_movement_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Stampede's slow.
pub fn stampede_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&STAMPEDE.slow_movement_speed).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Hitch a Ride's cart: more attack range for a melee passenger.
pub fn cart(laying: &Laying<'_>) -> EffectStat {
    if laying.form::<CartForm>() != CartForm::MeleePassenger {
        return EffectStat::ZERO;
    }
    EffectStat::of(StatDelta {
        attack_range: laying
            .int(&MOUNT.melee_attack_range)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}
