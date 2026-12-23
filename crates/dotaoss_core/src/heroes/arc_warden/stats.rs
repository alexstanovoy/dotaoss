//! What Arc Warden's effects do to stats.

use super::data::{
    ARC_WARDEN_FLUX_V as FLUX, ARC_WARDEN_MAGNETIC_FIELD_V as MAGNETIC_FIELD,
    ARC_WARDEN_RUNIC_INFUSION_V as RUNIC_INFUSION, ARC_WARDEN_SPARK_WRAITH_V as SPARK_WRAITH,
    ARC_WARDEN_TEMPEST_DOUBLE_V as TEMPEST_DOUBLE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Flux's slow on a victim standing alone.
pub fn flux_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&FLUX.move_speed_slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// Magnetic Field's attack speed.
pub fn magnetic_field_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&MAGNETIC_FIELD.attack_speed_bonus) as i16,
        ..StatDelta::ZERO
    })
}

/// Spark Wraith's slow.
pub fn spark_wraith_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&SPARK_WRAITH.move_speed_slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}

/// The Tempest Double's penalty: a slow in basis points and a whole-percent miss chance, both
/// growing in a straight line to their most over the double's lifetime.
pub fn tempest_double_penalty(laying: &Laying<'_>) -> EffectStat {
    let (elapsed, lifetime) = laying.age;
    let lifetime = i64::from(lifetime).max(1);
    let age = i64::from(elapsed).min(lifetime);
    let blind = i64::from(laying.int(&TEMPEST_DOUBLE.max_blind_chance) as i16);
    let slow = i64::from(laying.int(&TEMPEST_DOUBLE.max_slow) as i16);
    EffectStat::of(StatDelta {
        evasion_pct: -((blind * age / lifetime) as i16),
        move_speed_bp: -((slow * 100 * age / lifetime) as i32),
        ..StatDelta::ZERO
    })
}

/// Runic Infusion's attributes, gathered a stack a rune.
pub fn runic_infusion_stacks(laying: &Laying<'_>) -> EffectStat {
    let each = i64::from(
        laying
            .value(&RUNIC_INFUSION.all_attribute_bonus_per_stack)
            .0,
    );
    let tenths = (i64::from(laying.stacks) * each / 100).clamp(0, i64::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        str_tenths: tenths,
        agi_tenths: tenths,
        int_tenths: tenths,
        ..StatDelta::ZERO
    })
}
