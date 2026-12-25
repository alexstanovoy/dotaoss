//! What Clockwerk's effects do to stats.

use super::data::{
    RATTLETRAP_ARMOR_POWER_V as ARMOR_POWER, RATTLETRAP_JETPACK_V as JETPACK,
    RATTLETRAP_OVERCLOCKING_V as OVERCLOCKING, RATTLETRAP_ROCKET_FLARE_V as ROCKET_FLARE,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, stat_points};

effect_forms! {
    /// The Jetpack's flight, on its own or while Overclocking is on, which lends it its own speed.
    JetpackForm {
        Plain,
        Overclocked,
    }
}

/// The armor every Chainmail eaten gives (the laying's stacks).
pub fn armor_power_chainmail(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        armor_tenths: stat_points(
            laying.stacked(laying.int(&ARMOR_POWER.armor_per_chainmail) * 10),
        ),
        ..StatDelta::ZERO
    })
}

/// The recovery after Overclocking: movement and attacks stop (the script holds no number for it).
pub fn overclocking_debuff(_laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-100),
        attack_speed: -100,
        ..StatDelta::ZERO
    })
}

/// The speed the Jetpack gives while it flies.
pub fn jetpack(laying: &Laying<'_>) -> EffectStat {
    let speed = match laying.form::<JetpackForm>() {
        JetpackForm::Plain => laying.int(&JETPACK.bonus_speed),
        JetpackForm::Overclocked => laying.int(&OVERCLOCKING.jetpack_bonus_speed),
    };
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(speed as i16),
        ..StatDelta::ZERO
    })
}

/// The slow a Rocket Flare lays where it lands.
pub fn rocket_flare_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&ROCKET_FLARE.slow_pct) as i16)),
        ..StatDelta::ZERO
    })
}
