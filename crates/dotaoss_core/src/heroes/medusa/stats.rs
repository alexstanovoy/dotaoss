//! What Medusa's effects do to stats.

use super::data::{MEDUSA_SPLIT_SHOT_V as SPLIT_SHOT, MEDUSA_STONE_GAZE_V as STONE_GAZE};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The damage Split Shot takes off every arrow.
pub fn split_shot(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        outgoing_damage_pct: laying.int(&SPLIT_SHOT.damage_modifier) as i16,
        ..StatDelta::ZERO
    })
}

/// The haste Stone Gaze gives Medusa.
pub fn stone_gaze(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&STONE_GAZE.speed_boost).clamp(0, 300) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attack speed on whoever faces Medusa.
pub fn stone_gaze_facing(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&STONE_GAZE.slow).clamp(0, 100) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        attack_speed: -slow,
        ..StatDelta::ZERO
    })
}

/// Bonus physical damage taken while petrified by Stone Gaze.
pub fn stone_gaze_stone(laying: &Laying<'_>) -> EffectStat {
    EffectStat {
        incoming_physical_damage_pct: laying.int(&STONE_GAZE.bonus_physical_damage).clamp(0, 200)
            as i16,
        ..EffectStat::ZERO
    }
}
