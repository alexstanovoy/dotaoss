//! What Pugna's effects do to stats.

use super::data::PUGNA_DECREPIFY_V as DECREPIFY;
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Decrepify on an enemy (magic weakness + slow) or on an ally (heal amp + optional haste).
    DecrepifyForm {
        Enemy,
        Ally,
    }
}

/// What Decrepify does to its target (enemy magic amp + slow, or ally heal amp + optional haste).
pub fn decrepify(laying: &Laying<'_>) -> EffectStat {
    match laying.form::<DecrepifyForm>() {
        DecrepifyForm::Enemy => EffectStat::of(StatDelta {
            magic_resist_pct: laying.int(&DECREPIFY.bonus_spell_damage_pct) as i16,
            move_speed_bp: percent_to_bp(laying.int(&DECREPIFY.bonus_movement_speed) as i16),
            ..StatDelta::ZERO
        }),
        DecrepifyForm::Ally => {
            let heal_amp = laying.int(&DECREPIFY.bonus_heal_amp_pct_allies) as i16;
            EffectStat::of(StatDelta {
                heal_amp_pct: heal_amp,
                outgoing_heal_amp_pct: heal_amp,
                move_speed_bp: percent_to_bp(
                    laying.int(&DECREPIFY.bonus_movement_speed_allies) as i16
                ),
                ..StatDelta::ZERO
            })
        }
    }
}
