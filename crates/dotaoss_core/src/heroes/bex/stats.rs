//! What Bex & Bogg's effects do to stats.

use super::data::{
    BEX_COSMIC_HORRORS_V as COSMIC_HORRORS, BEX_ELDRITCH_GRASP_V as ELDRITCH_GRASP,
    BEX_HOWLING_MASS_V as HOWLING_MASS, BEX_MADNESS_V as MADNESS, BEX_TENDRIL_V as TENDRIL,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Madness tracker's L20 talent magic resistance reduction per stack (`-0.2%` per stack).
pub fn madness_tracker(laying: &Laying<'_>) -> EffectStat {
    let per_stack_bp = laying.value(&MADNESS.magic_resist_debuff_per_stack).0 / 10;
    EffectStat {
        magic_resist_bp: -per_stack_bp * i32::from(laying.stacks),
        ..EffectStat::ZERO
    }
}

/// Active Madness debuff stat bonuses (+150 AS, +35% MS, +150 attack range).
pub fn madness_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&MADNESS.attack_speed) as i16,
        move_speed_bp: percent_to_bp(laying.int(&MADNESS.movement_speed_pct) as i16),
        attack_range: laying.int(&MADNESS.attack_range_bonus) as i16,
        ..StatDelta::ZERO
    })
}

/// Eldritch Grasp latch slow (movement slow + attack speed slow if granted).
pub fn eldritch_grasp_latch(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&ELDRITCH_GRASP.slow_pct) as i16)),
        attack_speed: -(laying.int(&ELDRITCH_GRASP.attackspeed_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// The Howling Mass slow resistance (`100%`) and status resistance.
pub fn howling_mass(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        delta: StatDelta {
            status_resist_pct: laying.int(&HOWLING_MASS.status_resistance) as i16,
            ..StatDelta::ZERO
        },
        slow_resist_bp: laying.int(&HOWLING_MASS.slow_resistance) * 100,
        ..EffectStat::ZERO
    }
}

/// Tendril Slam brief movement slow (`-100%`).
pub fn tendril_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&TENDRIL.slow_pct) as i16),
        ..StatDelta::ZERO
    })
}

/// Cosmic Horror bonus attack speed from `horror_attack_speed` (including L25R Horror Haste).
pub fn cosmic_horror_behavior(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&COSMIC_HORRORS.horror_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}
