//! What Abaddon's effects do to stats.

use super::data::{
    ABADDON_DEATH_COIL_V as MIST_COIL, ABADDON_FROSTMOURNE_V as CURSE_OF_AVERNUS,
    ABADDON_WITHERING_MIST_V as WITHERING_MIST,
};
use crate::{EffectStat, Laying, StatDelta};

/// Mist Coil's haste on an ally.
pub fn mist_coil_ally_buff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: mist_coil_speed(laying),
        ..StatDelta::ZERO
    })
}

/// Mist Coil's slow on an enemy.
pub fn mist_coil_effect(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -mist_coil_speed(laying),
        ..StatDelta::ZERO
    })
}

fn mist_coil_speed(laying: &Laying<'_>) -> i16 {
    laying.int(&MIST_COIL.movement_speed_pct).clamp(0, 100) as i16
}

/// Curse of Avernus's slow on the unit it curses.
pub fn curse_of_avernus_debuff(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_pct: -(laying.int(&CURSE_OF_AVERNUS.curse_slow).clamp(0, 100) as i16),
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

/// Withering Mist's cut of health restoration at its least: a wearer at full health. How the
/// cut deepens as the wearer's health falls is the wearer's.
pub fn withering_mist(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        heal_amp_pct: -(laying
            .int(&WITHERING_MIST.min_heal_reduction_pct)
            .clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}
