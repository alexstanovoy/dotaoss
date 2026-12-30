//! What Crystal Maiden's effects do to stats.

use super::data::{
    CRYSTAL_MAIDEN_BRILLIANCE_AURA_V as BRILLIANCE_AURA,
    CRYSTAL_MAIDEN_CRYSTAL_NOVA_V as CRYSTAL_NOVA,
    CRYSTAL_MAIDEN_FREEZING_FIELD_V as FREEZING_FIELD,
};
use crate::{Buff, EffectStat, Laying, Stat, StatDelta, effect_forms, percent_to_bp};

effect_forms! {
    /// Whether an ally is outside or inside Crystal Maiden's Arcane Aura proximity radius.
    BrillianceAuraForm {
        Far,
        Near,
    }
}

/// Arcane Aura's flat mana regeneration (3x inside the proximity radius).
pub fn brilliance_aura_effect(laying: &Laying<'_>) -> EffectStat {
    let base = laying.value(&BRILLIANCE_AURA.base_mana_regen).0 / 10;
    let factor = match laying.form::<BrillianceAuraForm>() {
        BrillianceAuraForm::Far => 1,
        BrillianceAuraForm::Near => laying.int(&BRILLIANCE_AURA.proximity_bonus_factor).max(1),
    };
    EffectStat::of(StatDelta {
        mana_regen_hundredths: base
            .saturating_mul(factor)
            .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ..StatDelta::ZERO
    })
}

/// How slow Crystal Maiden walks through her own Freezing Field, which only her Scepter lets her.
pub fn freezing_field(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of(StatDelta {
        move_speed_bp: percent_to_bp(
            laying.int(&FREEZING_FIELD.shard_self_movement_speed_slow_pct) as i16,
        ),
        ..StatDelta::ZERO
    })
}

/// Crystal Nova's slow of movement and attacks.
pub fn crystal_nova_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::MovePct, laying.int(&CRYSTAL_NOVA.movespeed_slow)),
        (
            Stat::AttackSpeed,
            laying.int(&CRYSTAL_NOVA.attackspeed_slow),
        ),
    ])
}

/// [`crystal_nova_buff`] as a recording re-derives it.
pub fn crystal_nova(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&crystal_nova_buff(laying))
}

/// Freezing Field's slow of movement and attacks.
pub fn freezing_field_slow_buff(laying: &Laying<'_>) -> Buff {
    Buff::flat(&[
        (Stat::MovePct, laying.int(&FREEZING_FIELD.movespeed_slow)),
        (Stat::AttackSpeed, laying.int(&FREEZING_FIELD.attack_slow)),
    ])
}

/// [`freezing_field_slow_buff`] as a recording re-derives it.
pub fn freezing_field_slow(laying: &Laying<'_>) -> EffectStat {
    EffectStat::of_buff(&freezing_field_slow_buff(laying))
}
