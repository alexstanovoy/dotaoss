//! What Slark's effects do to stats.

use super::data::{
    SLARK_ESSENCE_SHIFT_V as ESSENCE_SHIFT, SLARK_SALTWATER_SHIV_V as SALTWATER_SHIV,
    SLARK_SHADOW_DANCE_V as SHADOW_DANCE,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The movement speed and regeneration stolen by each Saltwater Shiv stack.
pub fn saltwater_shiv_debuff(laying: &Laying<'_>) -> EffectStat {
    let ms = laying
        .int(&SALTWATER_SHIV.ms_steal)
        .clamp(0, i32::from(i16::MAX)) as i16;
    let regen = laying.int(&SALTWATER_SHIV.regen_steal).saturating_mul(100);
    EffectStat::of(
        StatDelta {
            move_speed: -ms,
            move_speed_bp: -percent_to_bp(ms),
            hp_regen_hundredths: -regen,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The agility every Essence Shift stack grants Slark.
pub fn essence_shift_buff(laying: &Laying<'_>) -> EffectStat {
    let agi = (laying.int(&ESSENCE_SHIFT.agi_gain) * 10).clamp(0, i32::from(i16::MAX)) as i16;
    EffectStat::of(
        StatDelta {
            agi_tenths: agi,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The agility every Essence Shift stack takes (the laying's stacks).
pub fn essence_shift_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(
        StatDelta {
            agi_tenths: -(laying.int(&ESSENCE_SHIFT.stat_loss) * 10) as i16,
            ..StatDelta::ZERO
        }
        .scaled(laying.stacks),
    )
}

/// The attack speed a talent gives Shadow Dance.
pub fn shadow_dance(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&SHADOW_DANCE.attack_speed).max(0) as i16,
        ..StatDelta::ZERO
    })
}

/// The health regeneration and movement speed bonus granted by Barracuda while unseen.
pub fn shadow_dance_passive_regen(laying: &Laying<'_>) -> EffectStat {
    let regen = laying.int(&SHADOW_DANCE.bonus_regen).saturating_mul(100);
    let ms = laying
        .int(&SHADOW_DANCE.bonus_movement_speed)
        .clamp(0, i32::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        hp_regen_hundredths: regen,
        move_speed_bp: percent_to_bp(ms),
        ..StatDelta::ZERO
    })
}
