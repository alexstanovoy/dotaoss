//! What Windranger's effects do to stats.

use super::data::{
    WINDRUNNER_POWERSHOT_V as POWERSHOT, WINDRUNNER_TAILWIND_V as TAILWIND,
    WINDRUNNER_WINDRUN_V as WINDRUN,
};
use crate::{EffectStat, Laying, StatDelta};

/// The slow a Powershot lays on a target it strikes, from the slow its arrow keeps in hundredths
/// of a percent (charged, and weaker by each target the arrow has struck), else the script's.
pub fn powershot_slow(laying: &Laying<'_>) -> EffectStat {
    let hundredths = laying
        .kept(0)
        .unwrap_or_else(|| laying.int(&POWERSHOT.slow) * 100);
    EffectStat::of(StatDelta {
        move_speed_pct: -((hundredths / 100) as i16),
        ..StatDelta::ZERO
    })
}

/// The speed and evasion Windrun gives.
pub fn windrun(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&WINDRUN.movespeed_bonus_pct) as i16,
        evasion_pct: laying.int(&WINDRUN.evasion_pct_tooltip) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed one stack of Tailwind gives.
pub fn tailwind(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: laying.int(&TAILWIND.movespeed_bonus) as i16,
        ..StatDelta::ZERO
    })
}
