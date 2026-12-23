//! What Mirana's effects do to stats.

use super::data::{MIRANA_INVIS_V as INVIS, MIRANA_LEAP_V as LEAP};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Moonlight Shadow on an ally of Mirana's, or on Mirana herself, who also deals more.
    MoonlightForm {
        Ally,
        Own,
    }
}

/// The haste of movement and attack the Leap gives.
pub fn leap_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&LEAP.leap_speedbonus)
                .clamp(0, i32::from(i16::MAX)) as i16,
        ),
        attack_speed: laying
            .int(&LEAP.leap_speedbonus_as)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// Moonlight Shadow's haste and evasion, and Mirana's own extra damage.
pub fn moonlight_shadow(laying: &Laying<'_>) -> EffectStat {
    let outgoing_damage_pct = match laying.form::<MoonlightForm>() {
        MoonlightForm::Ally => 0,
        MoonlightForm::Own => laying
            .int(&INVIS.bonus_outgoing_damage_pct)
            .clamp(0, i32::from(i16::MAX)) as i16,
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying
                .int(&INVIS.bonus_movement_speed)
                .clamp(0, i32::from(i16::MAX)) as i16,
        ),
        evasion_pct: laying.int(&INVIS.evasion).clamp(0, 100) as i16,
        outgoing_damage_pct,
        ..StatDelta::ZERO
    })
}
