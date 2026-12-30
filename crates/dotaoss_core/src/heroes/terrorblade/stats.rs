//! What Terrorblade's effects do to stats.

use super::data::{
    TERRORBLADE_DARK_UNITY_V as DARK_UNITY, TERRORBLADE_DEMON_ZEAL_V as DEMON_ZEAL,
    TERRORBLADE_METAMORPHOSIS_V as METAMORPHOSIS, TERRORBLADE_REFLECTION_V as REFLECTION,
};
use crate::effect_stat::effect_forms;
use crate::{EffectStat, Laying, StatDelta, percent_to_bp, tenths_to_hundredths};

effect_forms! {
    /// Dark Unity on an illusion near its caster, or away from him.
    DarkUnityForm {
        Near,
        Far,
    }
}

/// The attack range and base damage Metamorphosis gives.
pub fn metamorphosis(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_range: laying.int(&METAMORPHOSIS.bonus_range) as i16,
        damage: laying.int(&METAMORPHOSIS.bonus_damage) as i16,
        ..StatDelta::ZERO
    })
}

/// The slow of movement and attacks a Reflection lays.
pub fn reflection_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(-(laying.int(&REFLECTION.move_slow) as i16)),
        attack_speed: -(laying.int(&REFLECTION.attack_slow) as i16),
        ..StatDelta::ZERO
    })
}

/// The speed, attack speed and health regeneration Demon Zeal gives.
pub fn demon_zeal(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        attack_speed: laying.int(&DEMON_ZEAL.berserk_bonus_attack_speed) as i16,
        move_speed: laying.int(&DEMON_ZEAL.berserk_bonus_movement_speed) as i16,
        hp_regen_hundredths: tenths_to_hundredths((laying.int(&DEMON_ZEAL.hp_regen) * 10) as i16),
        ..StatDelta::ZERO
    })
}

/// The damage Dark Unity lends an illusion, more or less by how near its caster it stands.
pub fn dark_unity(laying: &Laying<'_>) -> EffectStat {
    let pct = match laying.form::<DarkUnityForm>() {
        DarkUnityForm::Near => laying.int(&DARK_UNITY.inside_radius_bonus_damage_pct),
        DarkUnityForm::Far => laying.int(&DARK_UNITY.outside_radius_bonus_damage_pct),
    };
    EffectStat::of(StatDelta {
        outgoing_damage_pct: pct as i16,
        ..StatDelta::ZERO
    })
}
