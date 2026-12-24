//! What Muerta's effects do to stats.

use super::data::{
    MUERTA_DEAD_SHOT_V as DEAD_SHOT, MUERTA_PIERCE_THE_VEIL_V as PIERCE_THE_VEIL,
    MUERTA_SPECTRAL_SLUG_V as SPECTRAL_SLUG, MUERTA_SUPERNATURAL_V as SUPERNATURAL,
    MUERTA_THE_CALLING_V as THE_CALLING,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow where Dead Shot lands.
pub fn dead_shot_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&DEAD_SHOT.impact_slow_percent) as i16),
        ..StatDelta::ZERO
    })
}

/// The slow of the revenants of The Calling.
pub fn the_calling_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&THE_CALLING.aura_movespeed_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// What a Spectral Slug does to its target: the slow, and the spells it makes it take more of.
pub fn spectral_slug_ethereal(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&SPECTRAL_SLUG.slow_pct) as i16),
        magic_resist_pct: laying.int(&SPECTRAL_SLUG.bonus_spell_damage_pct) as i16,
        ..StatDelta::ZERO
    })
}

/// The damage Pierce the Veil adds.
pub fn pierce_the_veil(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(laying.int(&PIERCE_THE_VEIL.base_damage_percent) as i16),
        ..StatDelta::ZERO
    })
}

/// The spell amplification one Supernatural stack gives.
pub fn supernatural_stacks(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            spell_amp_pct: laying
                .int(&SUPERNATURAL.spell_amp_per_stack)
                .clamp(0, i32::from(i16::MAX)) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}
