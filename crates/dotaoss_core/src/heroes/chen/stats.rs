//! What Chen's effects do to stats.

use super::data::{
    CHEN_DIVINE_FAVOR_V as DIVINE_FAVOR, CHEN_HAND_OF_GOD_V as HAND_OF_GOD,
    CHEN_PENITENCE_V as PENITENCE, CHEN_ZEALOT_V as ZEALOT,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

effect_forms! {
    /// A convert of Chen's, or his Anointed Zealot, which adds flat base damage.
    ZealotForm {
        Convert,
        Anointed,
    }
}

/// Penitence's slow.
pub fn penitence(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(laying.int(&PENITENCE.bonus_movement_speed) as i16),
        ..StatDelta::ZERO
    })
}

/// Penitence's attack speed for the allies attacking its victim.
pub fn penitence_attack_speed(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&PENITENCE.bonus_attack_speed) as i16,
        ..StatDelta::ZERO
    })
}

/// Divine Favor's armor and heal amplification.
pub fn divine_favor(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: laying
            .int(&DIVINE_FAVOR.bonus_armor)
            .saturating_mul(10)
            .clamp(0, i32::from(i16::MAX)) as i16,
        heal_amp_pct: laying.int(&DIVINE_FAVOR.heal_amp) as i16,
        ..StatDelta::ZERO
    })
}

/// Divine Favor's aura of health regeneration.
pub fn divine_favor_aura(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(
            (laying.value(&DIVINE_FAVOR.heal_rate).0 / 100).clamp(0, i32::from(i16::MAX)) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// The Scepter's Hand of God shelter: magic resistance.
pub fn hand_of_god_scepter(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        magic_resist_pct: laying.int(&HAND_OF_GOD.debuff_immune_resist) as i16,
        ..StatDelta::ZERO
    })
}

/// Zealot's bonuses on a convert: speed, and a base and spell damage amplification; Chen's
/// Anointed Zealot adds flat base damage.
pub fn holy_persuasion(laying: &Laying<'_>) -> EffectStat {
    let amp = laying.int(&ZEALOT.damage_bonus) as i16;
    let flat = if laying.form::<ZealotForm>() == ZealotForm::Anointed {
        laying.int(&ZEALOT.damage) as i16
    } else {
        0
    };
    EffectStat::of(StatDelta {
        move_speed: laying.int(&ZEALOT.movement_speed_bonus) as i16,
        damage_bp: percent_to_bp(amp),
        spell_amp_pct: amp,
        damage: flat,
        ..StatDelta::ZERO
    })
}
