//! What Undying's effects do to stats.

use super::data::{
    UNDYING_BITE_V as BITE, UNDYING_DECAY_V as DECAY, UNDYING_FLESH_GOLEM_V as FLESH_GOLEM,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Deathlust on a Tombstone zombie's victim, stack by stack, or on the zombie itself once its
    /// victim runs low.
    DeathlustForm {
        Chill,
        Frenzy,
    }
}

/// A Strength steal in tenths, kept within what a stat change holds.
fn strength_tenths(strength: i32) -> i16 {
    strength
        .saturating_mul(10)
        .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}

/// The Strength one cast of Decay takes from one enemy hero.
fn strength_stolen(laying: &Laying<'_>) -> u16 {
    laying.int(&DECAY.str_steal).max(0) as u16
}

/// The Strength Decay takes from an enemy hero.
pub fn decay_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        str_tenths: strength_tenths(-i32::from(strength_stolen(laying))),
        ..StatDelta::ZERO
    })
}

/// The Strength Decay gives Undying: what it took from each of the heroes (the stacks).
pub fn decay_buff(laying: &Laying<'_>) -> EffectStat {
    let total =
        (u32::from(strength_stolen(laying)) * u32::from(laying.stacks)).min(u32::from(u16::MAX));
    EffectStat::of(StatDelta {
        str_tenths: strength_tenths(total as i32),
        ..StatDelta::ZERO
    })
}

/// The slow of movement and damage Undying's Bite lays on a hero.
pub fn undying_bite(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&BITE.zombie_slow) as i16)),
        damage_bp: -percent_to_bp(laying.int(&BITE.zombie_damage_reduction) as i16),
        ..StatDelta::ZERO
    })
}

/// A Tombstone zombie's Deathstrike slow on its victim (per stack).
pub fn tombstone_zombie_deathlust(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(match laying.form::<DeathlustForm>() {
        DeathlustForm::Chill => StatDelta {
            move_speed_bp: percent_to_bp(-5),
            ..StatDelta::ZERO
        },
        DeathlustForm::Frenzy => StatDelta {
            move_speed_bp: percent_to_bp([35, 40, 45, 50][laying.rank.min(3)]),
            attack_speed: [50, 60, 70, 80][laying.rank.min(3)],
            ..StatDelta::ZERO
        },
    })
}

/// A Tombstone zombie's own Deathlust frenzy haste when its victim is below 40% HP.
pub fn tombstone_zombie_haste(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp([35, 40, 45, 50][laying.rank.min(3)]),
        attack_speed: [50, 60, 70, 80][laying.rank.min(3)],
        ..StatDelta::ZERO
    })
}

/// The speed Flesh Golem gives.
pub fn flesh_golem(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: laying.int(&FLESH_GOLEM.movement_bonus) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow and the extra damage taken a plague lays on whoever Flesh Golem strikes.
pub fn flesh_golem_plague(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&FLESH_GOLEM.slow).abs() as i16)),
        incoming_damage_bp: percent_to_bp(laying.int(&FLESH_GOLEM.damage_amp) as i16),
        ..StatDelta::ZERO
    })
}
