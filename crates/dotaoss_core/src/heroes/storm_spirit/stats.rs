//! What Storm Spirit's effects do to stats.

use super::data::{STORM_SPIRIT_GALVANIZED_V as GALVANIZED, STORM_SPIRIT_OVERLOAD_V as OVERLOAD};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of movement and attacks Overload's burst lays.
pub fn overload_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&OVERLOAD.overload_move_slow) as i16),
        attack_speed: laying.int(&OVERLOAD.overload_attack_slow) as i16,
        ..StatDelta::ZERO
    })
}

/// The attack speed Electric Rave gives.
pub fn electric_rave(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: OVERLOAD
            .shard_attack_speed_bonus
            .value
            .talented(0, |k| k == "special_bonus_shard")
            .int() as i16,
        ..StatDelta::ZERO
    })
}

/// The mana regeneration Galvanized gives for the heroes it has taken from: the permanent
/// kills and the temporary ones, which the effect keeps (in that order).
pub fn galvanized(laying: &Laying<'_>) -> EffectStat {
    let permanent = i64::from(laying.kept(0).unwrap_or(0));
    let temporary = i64::from(laying.kept(1).unwrap_or(0));
    let total_milli = permanent * i64::from(laying.value(&GALVANIZED.perma_mp_per_kill).0)
        + temporary * i64::from(laying.value(&GALVANIZED.mp_per_kill).0);
    EffectStat::of(StatDelta {
        mana_regen_hundredths: ((total_milli + 5) / 10).clamp(0, i64::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}
