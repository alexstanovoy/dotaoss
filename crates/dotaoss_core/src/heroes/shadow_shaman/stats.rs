//! What Shadow Shaman's effects do to stats.

use super::data::{
    SHADOW_SHAMAN_FOWL_PLAY_V as FOWL_PLAY, SHADOW_SHAMAN_MASS_SERPENT_WARD_V as MASS_SERPENT_WARD,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The share of the damage Fowl Play lets its wearer take no longer.
pub fn fowl_play_damage_reduction(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(
            -(laying.int(&FOWL_PLAY.damage_reduction_pct).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// The speed a chicken runs at.
pub fn fowl_play_chicken(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying.int(&FOWL_PLAY.movespeed_bonus_pct).clamp(-100, 300) as i16
        ),
        ..StatDelta::ZERO
    })
}

/// The range a Mass Serpent Ward attacks from besides.
pub fn serpent_ward(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_range: laying
            .int(&MASS_SERPENT_WARD.bonus_attack_range)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}
