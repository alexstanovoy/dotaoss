//! What Templar Assassin's effects do to stats.

use super::data::{
    TEMPLAR_ASSASSIN_INNER_PEACE_V as INNER_PEACE, TEMPLAR_ASSASSIN_MELD_V as MELD,
    TEMPLAR_ASSASSIN_PSIONIC_TRAP_V as PSIONIC_TRAP, TEMPLAR_ASSASSIN_REFRACTION_V as REFRACTION,
};
use crate::effect_stat::share;
use crate::{EffectStat, Laying, Lv, StatDelta, percent_to_bp, stat_points, tenths_to_hundredths};

/// The bonus attack damage Refraction gives.
pub fn refraction_damage(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        damage: laying.int(&REFRACTION.bonus_damage) as i16,
        ..StatDelta::ZERO
    })
}

/// The attack range Meld gives.
pub fn meld(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_range: laying
            .int(&MELD.attack_range_bonus)
            .clamp(0, i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// The armor a Meld strike takes, as the strike kept it (else as the caster has it).
pub fn meld_armor(laying: &Laying<'_>) -> EffectStat {
    let reduction = laying
        .kept_or(0, &MELD.bonus_armor)
        .abs()
        .min(i32::from(i16::MAX)) as i16;
    EffectStat::of(StatDelta {
        armor_tenths: -reduction.saturating_mul(10),
        ..StatDelta::ZERO
    })
}

/// The slow of a Psionic Trap, which deepens from its least to its most as the trap charges. Its
/// age is the ticks the trap has charged and the ticks it takes to charge fully; uncharged at
/// no age.
pub fn psionic_trap_slow(laying: &Laying<'_>) -> EffectStat {
    let least = laying.int(&PSIONIC_TRAP.movement_speed_min);
    let most = laying.int(&PSIONIC_TRAP.movement_speed_max);
    let (charge, full) = laying.age;
    let slow = match full {
        0 => least,
        _ => least + share(most - least, charge, full),
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(stat_points(-slow)),
        ..StatDelta::ZERO
    })
}

/// The health and mana regeneration Inner Peace gives, which grow over the ticks it ramps. Its
/// age's first number is the ticks its wearer has meditated; the second is not read.
pub fn inner_peace(laying: &Laying<'_>) -> EffectStat {
    let ramp = laying
        .value(&INNER_PEACE.time_until_max_bonus)
        .secs()
        .ticks()
        .max(1);
    let elapsed = laying.age.0.min(ramp);
    let scaled = |regen: &Lv, units: i64| {
        let most = laying.value(regen).0.max(0);
        (i64::from(most) * i64::from(elapsed) / (i64::from(ramp) * units)) as i16
    };
    EffectStat::of(StatDelta {
        hp_regen_hundredths: tenths_to_hundredths(scaled(&INNER_PEACE.max_hp_regen, 100)),
        mana_regen_hundredths: scaled(&INNER_PEACE.max_mana_regen, 10),
        ..StatDelta::ZERO
    })
}
