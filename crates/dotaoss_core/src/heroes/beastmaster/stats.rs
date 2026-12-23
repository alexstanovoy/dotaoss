//! What Beastmaster's effects do to stats.

use super::data::{
    BEASTMASTER_INNER_BEAST_V as INNER_BEAST, BEASTMASTER_PRIMAL_ROAR_V as PRIMAL_ROAR,
    BEASTMASTER_SUMMON_RAZORBACK_V as SUMMON_RAZORBACK,
    BEASTMASTER_THUNDERHIDE_DRUM_V as THUNDERHIDE_DRUM,
};
use crate::neutral_data::BIG_THUNDER_LIZARD_SLAM as THUNDERHIDE_SLAM;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Primal Roar's slow on the units beside its path.
pub fn primal_roar_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&PRIMAL_ROAR.slow_movement_speed_pct) as i16),
        attack_speed: laying.int(&PRIMAL_ROAR.slow_attack_speed_pct) as i16,
        ..StatDelta::ZERO
    })
}

/// Primal Roar's haste on Beastmaster's own units.
pub fn primal_roar_speed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&PRIMAL_ROAR.movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// A Razorback's poison: the same cut of move and attack speed.
pub fn boar_poison(laying: &Laying<'_>) -> EffectStat {
    let slow = laying.int(&SUMMON_RAZORBACK.boar_moveslow_tooltip) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-slow),
        attack_speed: -slow,
        ..StatDelta::ZERO
    })
}

/// Inner Beast's attack speed.
pub fn inner_beast(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&INNER_BEAST.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// The Thunderhide's slam: its creep's slam script, which no bonus changes.
pub fn thunderhide_slam(_: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(THUNDERHIDE_SLAM.first("movespeed_slow").int() as i16),
        attack_speed: THUNDERHIDE_SLAM.first("attack_slow_tooltip").int() as i16,
        ..StatDelta::ZERO
    })
}

/// The Thunderhide's drums: attack damage percent per stack from `beastmaster_thunderhide_drum`.
pub fn thunderhide_drum(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            damage_bp: percent_to_bp(laying.int(&THUNDERHIDE_DRUM.bonus_pct_per_stack) as i16),
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}
