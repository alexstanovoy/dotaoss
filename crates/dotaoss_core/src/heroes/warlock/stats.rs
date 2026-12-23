//! What Warlock's effects do to stats.

use super::WARLOCK_IMP_UNIT;
use super::data::{
    WARLOCK_ELDRITCH_SUMMONING_V as ELDRITCH_SUMMONING, WARLOCK_RAIN_OF_CHAOS_V as RAIN_OF_CHAOS,
    WARLOCK_SHADOW_WORD_V as SHADOW_WORD, WARLOCK_UPHEAVAL_V as UPHEAVAL,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Shadow Word on an enemy, which it slows, or on an ally, whom it hastes.
    ShadowWordForm {
        Enemy,
        Ally,
    }
}

impl ShadowWordForm {
    /// The form of a word on an ally, or else on an enemy.
    pub fn on(ally: bool) -> Self {
        if ally { Self::Ally } else { Self::Enemy }
    }
}

/// The speed Shadow Word takes from an enemy or gives an ally: the Shard's, which the word
/// keeps as it is cast.
pub fn shadow_word(laying: &Laying<'_>) -> EffectStat {
    let speed = laying.kept_or(0, &SHADOW_WORD.shard_movement_speed_pct) as i16;
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(match laying.form::<ShadowWordForm>() {
            ShadowWordForm::Enemy => -speed,
            ShadowWordForm::Ally => speed,
        }),
        ..StatDelta::ZERO
    })
}

/// The slow Upheaval lays, deepening by the second it has been cast (the age) up to its most.
pub fn upheaval(laying: &Laying<'_>) -> EffectStat {
    let per_second = laying.int(&UPHEAVAL.slow_per_second);
    let grown = ((i64::from(laying.age.0) * i64::from(per_second))
        / i64::from(crate::rules::TICKS_PER_SECOND)) as i32;
    let slow = grown
        .max(per_second / 2)
        .min(laying.int(&UPHEAVAL.max_slow));
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(slow as i16)),
        ..StatDelta::ZERO
    })
}

/// The attack speed Upheaval gives allies, growing by the second it has been cast (the age) up
/// to sixteen seconds' worth.
pub fn upheaval_ally(laying: &Laying<'_>) -> EffectStat {
    let per_second = laying.int(&UPHEAVAL.aspd_per_second);
    let grown = ((i64::from(laying.age.0) * i64::from(per_second))
        / i64::from(crate::rules::TICKS_PER_SECOND)) as i32;
    let attack_speed = grown.max(per_second / 2).min(per_second * 16);
    EffectStat::of(StatDelta {
        attack_speed: attack_speed as i16,
        ..StatDelta::ZERO
    })
}

/// The armor and damage resistance a golem's Permanent Immolation gives it.
pub fn golem_immolation(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: (laying.int(&RAIN_OF_CHAOS.bonus_armor) * 10) as i16,
        incoming_damage_bp: percent_to_bp(-(laying.int(&RAIN_OF_CHAOS.bonus_damage_resist) as i16)),
        ..StatDelta::ZERO
    })
}

/// The speed a Minor Imp has over the one its unit holds.
pub fn imp_speed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed: (laying.int(&ELDRITCH_SUMMONING.imp_speed) - WARLOCK_IMP_UNIT.move_speed)
            as i16,
        ..StatDelta::ZERO
    })
}
