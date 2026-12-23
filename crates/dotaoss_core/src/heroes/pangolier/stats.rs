//! What Pangolier's effects do to stats.

use super::data::{
    PANGOLIER_GYROSHELL_V as GYROSHELL, PANGOLIER_LUCKY_SHOT_V as LUCKY_SHOT,
    PANGOLIER_ROLLUP_V as ROLLUP, PANGOLIER_SWASHBUCKLE_V as SWASHBUCKLE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Swashbuckle's slow.
pub fn swashbuckle_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&SWASHBUCKLE.slow_percent).abs() as i16)),
        ..StatDelta::ZERO
    })
}

/// The armor and attack speed a Lucky Shot takes off.
pub fn lucky_shot(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: -(laying.int(&LUCKY_SHOT.armor) * 10) as i16,
        attack_speed: -(laying.int(&LUCKY_SHOT.attack_slow).abs() as i16),
        ..StatDelta::ZERO
    })
}

/// The magic resistance Pangolier has rolled into a ball.
pub fn rollup(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&ROLLUP.magic_resistance) as i16,
        ..StatDelta::ZERO
    })
}

/// The magic resistance Pangolier has while he rolls.
pub fn gyroshell(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&GYROSHELL.magic_resistance) as i16,
        ..StatDelta::ZERO
    })
}
