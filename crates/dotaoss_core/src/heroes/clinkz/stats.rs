//! What Clinkz's effects do to stats.

use super::data::{CLINKZ_STRAFE_V as STRAFE, CLINKZ_WIND_WALK_V as WIND_WALK};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Strafe on Clinkz, or on a Skeleton Archer: a share of the attack speed his own Strafe
    /// gives, which the laying holds as its stacks.
    StrafeForm {
        Clinkz,
        Archer,
    }
}

/// Strafe's attack speed and range on Clinkz, or an archer's share of his attack speed.
pub fn strafe(laying: &Laying<'_>) -> EffectStat {
    if laying.form::<StrafeForm>() == StrafeForm::Archer {
        let share = laying.int(&STRAFE.archer_attack_speed_pct);
        return EffectStat::of(StatDelta {
            attack_speed: (i32::from(laying.stacks) * share / 100) as i16,
            ..StatDelta::ZERO
        });
    }
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&STRAFE.attack_speed_bonus) as i16,
        attack_range: laying.int(&STRAFE.attack_range_bonus) as i16,
        ..StatDelta::ZERO
    })
}

/// Skeleton Walk's haste.
pub fn wind_walk(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&WIND_WALK.move_speed_bonus_pct) as i16),
        ..StatDelta::ZERO
    })
}
