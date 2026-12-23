//! What Night Stalker's effects do to stats.

use super::data::{NIGHT_STALKER_DARKNESS_V as DARKNESS, NIGHT_STALKER_VOID_V as VOID};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow of movement and attack speed Void leaves.
pub fn void(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&VOID.movespeed_slow) as i16)),
        attack_speed: -(laying.int(&VOID.attackspeed_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// The damage Dark Ascension adds.
pub fn dark_ascension(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage: laying.int(&DARKNESS.bonus_damage) as i16,
        ..StatDelta::ZERO
    })
}
