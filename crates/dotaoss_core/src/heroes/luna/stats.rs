//! What Luna's effects do to stats.

use super::data::{LUNA_LUNAR_BLESSING_V as LUNAR_BLESSING, LUNA_LUNAR_ORBIT_V as LUNAR_ORBIT};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Lunar Blessing on an ally of Luna's, or on Luna herself, whose bonus is her own.
    LunarBlessingForm {
        Ally,
        Own,
    }
}

/// Lunar Orbit's cut of the damage Luna takes, and her haste.
pub fn lunar_orbit(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        incoming_damage_bp: percent_to_bp(
            -(laying.int(&LUNAR_ORBIT.rotating_glaives_damage_reduction) as i16),
        ),
        move_speed_bp: percent_to_bp(laying.int(&LUNAR_ORBIT.bonus_movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// Lunar Blessing's bonus damage.
pub fn lunar_blessing(laying: &Laying<'_>) -> EffectStat {
    let damage = match laying.form::<LunarBlessingForm>() {
        LunarBlessingForm::Ally => &LUNAR_BLESSING.bonus_damage,
        LunarBlessingForm::Own => &LUNAR_BLESSING.self_bonus_damage,
    };
    EffectStat::of(StatDelta {
        damage: laying.int(damage) as i16,
        ..StatDelta::ZERO
    })
}
