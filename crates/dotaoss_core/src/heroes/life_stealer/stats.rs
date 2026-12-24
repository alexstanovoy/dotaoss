//! What Lifestealer's effects do to stats.

use super::data::{
    LIFE_STEALER_GHOUL_FRENZY_V as GHOUL_FRENZY, LIFE_STEALER_INFEST_V as INFEST,
    LIFE_STEALER_OPEN_WOUNDS_V as OPEN_WOUNDS, LIFE_STEALER_RAGE_V as RAGE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Rage's magic resistance and haste.
pub fn rage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&RAGE.magic_resist) as i16,
        move_speed_bp: percent_to_bp(laying.int(&RAGE.movespeed_bonus) as i16),
        ..StatDelta::ZERO
    })
}

/// Open Wounds' slow as it is laid, its first step: it ebbs from there in steps.
pub fn open_wounds(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(OPEN_WOUNDS.slow_steps.at(0).int() as i16),
        ..StatDelta::ZERO
    })
}

/// The health regeneration, a share of most health, Lifestealer has while he infests.
pub fn infest(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_pct: laying.int(&INFEST.self_regen) as i16 * 100,
        ..StatDelta::ZERO
    })
}

/// The speed Infest gives the ally that carries Lifestealer.
pub fn infest_effect(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&INFEST.bonus_movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// The attack speed Ghoul Frenzy gives its owner at `hero_level`.
pub fn ghoul_frenzy_attack_speed(hero_level: u8) -> i32 {
    GHOUL_FRENZY
        .attack_speed_bonus
        .held_at_hero_level(0, hero_level, |_| false)
        .trunc()
}
