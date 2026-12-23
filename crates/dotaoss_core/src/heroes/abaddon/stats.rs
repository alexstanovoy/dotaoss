//! What Abaddon's effects do to stats.

use super::data::{
    ABADDON_DEATH_COIL_V as MIST_COIL, ABADDON_FROSTMOURNE_V as CURSE_OF_AVERNUS,
    ABADDON_WITHERING_MIST_V as WITHERING_MIST,
};
use dotaoss_proto::Fixed;

use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

effect_forms! {
    /// Mist Coil on an enemy, which it slows, or on an ally, whom it hastes.
    MistCoilForm {
        Enemy,
        Ally,
    }
}

/// The speed Mist Coil takes from an enemy or gives an ally.
pub fn mist_coil_effect(laying: &Laying<'_>) -> EffectStat {
    let speed = mist_coil_speed(laying);
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(match laying.form::<MistCoilForm>() {
            MistCoilForm::Enemy => -speed,
            MistCoilForm::Ally => speed,
        }),
        ..StatDelta::ZERO
    })
}

/// Mist Coil's haste on an ally, under the effect it was laid as before.
pub fn mist_coil_ally_buff(laying: &Laying<'_>) -> EffectStat {
    mist_coil_effect(&laying.with_form(MistCoilForm::Ally))
}

fn mist_coil_speed(laying: &Laying<'_>) -> i16 {
    laying.int(&MIST_COIL.movement_speed_pct).clamp(0, 100) as i16
}

/// Curse of Avernus's slow on the unit it curses.
pub fn curse_of_avernus_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            -(laying.int(&CURSE_OF_AVERNUS.curse_slow).clamp(0, 100) as i16),
        ),
        ..StatDelta::ZERO
    })
}

/// Curse of Avernus's attack speed for an ally attacking a cursed unit: the curse's owner gains
/// more than the others.
pub fn curse_of_avernus_buff(laying: &Laying<'_>) -> EffectStat {
    let speed = if laying.on_caster {
        &CURSE_OF_AVERNUS.curse_self_attack_speed
    } else {
        &CURSE_OF_AVERNUS.curse_attack_speed
    };
    EffectStat {
        attack_speed: laying.fixed(speed),
        ..EffectStat::ZERO
    }
}

/// Withering Mist's cut of health restoration, from its least on a wearer at full health to its
/// most on one with none. It keeps its least and most, in percent.
pub fn withering_mist(laying: &Laying<'_>) -> EffectStat {
    let least = laying
        .kept_or(0, &WITHERING_MIST.min_heal_reduction_pct)
        .clamp(0, 100);
    let most = laying
        .kept_or(1, &WITHERING_MIST.max_heal_reduction_pct)
        .clamp(least, 100);
    let deeper = Fixed::from_int(most * 100 - least * 100) * (Fixed::ONE - laying.wearer_health);
    EffectStat {
        restoration_cut_bp: least * 100 + deeper.to_int(),
        ..EffectStat::ZERO
    }
}
