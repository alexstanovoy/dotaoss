//! What Dragon Knight's effects do to stats.

use super::data::{
    DRAGON_KNIGHT_BREATHE_FIRE_V as BREATHE_FIRE,
    DRAGON_KNIGHT_ELDER_DRAGON_FORM_V as ELDER_DRAGON_FORM,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// Breathe Fire's cut of the damage the wearer's attacks deal.
pub fn breathe_fire_reduction(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        outgoing_damage_pct: -(laying.int(&BREATHE_FIRE.reduction).abs() as i16),
        ..StatDelta::ZERO
    })
}

/// Elder Dragon Form's haste, reach and magic resistance; the form's rank is the laying's.
pub fn elder_dragon_form(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: laying.int(&ELDER_DRAGON_FORM.bonus_movement_speed) as i16,
        attack_range: laying.int(&ELDER_DRAGON_FORM.bonus_attack_range) as i16,
        magic_resist_pct: laying.int(&ELDER_DRAGON_FORM.magic_resistance) as i16,
        ..StatDelta::ZERO
    })
}

/// Frost Breath's slow of move and attack speed.
pub fn frost_breath_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying
                .int(&ELDER_DRAGON_FORM.frost_bonus_movement_speed)
                .abs() as i16),
        ),
        attack_speed: -(laying
            .int(&ELDER_DRAGON_FORM.frost_bonus_attack_speed)
            .abs() as i16),
        ..StatDelta::ZERO
    })
}
