//! What Primal Beast's effects do to stats.

use super::data::{PRIMAL_BEAST_TRAMPLE_V as TRAMPLE, PRIMAL_BEAST_UPROAR_V as UPROAR};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The magic resistance Trample gives.
pub fn trample(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&TRAMPLE.bonus_magic_resistance).clamp(0, 100) as i16,
        ..StatDelta::ZERO
    })
}

/// The attack damage and armor a roar gives for each Uproar stack it consumed (the laying's
/// stacks).
pub fn uproar_roar(laying: &Laying<'_>) -> EffectStat {
    let stacks = i32::from(laying.stacks);
    EffectStat::of(StatDelta {
        damage: (stacks * laying.int(&UPROAR.bonus_damage_per_stack)).clamp(0, i32::from(i16::MAX))
            as i16,
        armor_tenths: (stacks * laying.int(&UPROAR.roared_bonus_armor) * 10)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow a roar lays for each Uproar stack it consumed (the laying's stacks).
pub fn uproar_slow(laying: &Laying<'_>) -> EffectStat {
    let stacks = i32::from(laying.stacks);
    let slow = (stacks * laying.int(&UPROAR.move_slow_per_stack)).clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        ..StatDelta::ZERO
    })
}
