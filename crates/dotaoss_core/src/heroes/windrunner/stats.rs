//! What Windranger's effects do to stats.

use super::data::{
    WINDRUNNER_POWERSHOT_V as POWERSHOT, WINDRUNNER_TAILWIND_V as TAILWIND,
    WINDRUNNER_WINDRUN_V as WINDRUN,
};
use dotaoss_proto::Fixed;

use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The slow a Powershot lays on a target it strikes, from the slow its arrow keeps in hundredths
/// of a percent (charged, and weaker by each target the arrow has struck), else the script's.
pub fn powershot_slow(laying: &Laying<'_>) -> EffectStat {
    let hundredths = laying
        .kept(0)
        .unwrap_or_else(|| laying.int(&POWERSHOT.slow) * 100);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-((hundredths / 100) as i16)),
        ..StatDelta::ZERO
    })
}

/// The speed and evasion Windrun gives.
pub fn windrun(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&WINDRUN.movespeed_bonus_pct) as i16),
        evasion_pct: laying.int(&WINDRUN.evasion_pct_tooltip) as i16,
        ..StatDelta::ZERO
    })
}

/// The speed one stack of Tailwind gives, and the speed its stacks give together at the age of
/// the effect, the number a stack took as it was laid being the first the effect kept: whole
/// until half the effect's lifetime is gone, then falling to nothing.
pub fn tailwind(laying: &Laying<'_>) -> EffectStat {
    let per_stack = laying.kept_or(0, &TAILWIND.movespeed_bonus);
    let together = Fixed::from_int(per_stack.saturating_mul(i32::from(laying.stacks)));
    EffectStat {
        delta: StatDelta {
            move_speed_bp: percent_to_bp(per_stack as i16),
            ..StatDelta::ZERO
        },
        pace: laying.fade_after_half(together),
        ..EffectStat::ZERO
    }
}
