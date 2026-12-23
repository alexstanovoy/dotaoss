//! What Vengeful Spirit's effects do to stats.

use super::data::{
    VENGEFULSPIRIT_COMMAND_AURA_V as VENGEANCE_AURA,
    VENGEFULSPIRIT_WAVE_OF_TERROR_V as WAVE_OF_TERROR,
};
use crate::{EffectStat, Laying, StatDelta, percent_to_bp};

/// The armor and damage Wave of Terror takes from the enemies it crosses.
pub fn wave_of_terror(laying: &Laying<'_>) -> EffectStat {
    let armor = laying.int(&WAVE_OF_TERROR.armor_reduction);
    let attack = laying.int(&WAVE_OF_TERROR.attack_reduction);
    EffectStat::of(StatDelta {
        armor_tenths: (armor * 10).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        outgoing_damage_pct: -(attack.clamp(0, 100) as i16),
        ..StatDelta::ZERO
    })
}

/// The share of Wave of Terror's cut that its caster takes for himself.
pub fn wave_of_terror_buff(laying: &Laying<'_>) -> EffectStat {
    let steal_pct = laying.int(&WAVE_OF_TERROR.steal_pct);
    let armor = laying.int(&WAVE_OF_TERROR.armor_reduction).abs();
    let attack = laying.int(&WAVE_OF_TERROR.attack_reduction).abs();
    EffectStat::of(StatDelta {
        armor_tenths: (armor * 10 * steal_pct / 100) as i16,
        outgoing_damage_pct: (attack * steal_pct / 100) as i16,
        ..StatDelta::ZERO
    })
}

/// The damage Vengeance Aura gives allied heroes, and more to its carrier.
pub fn vengeance_aura(laying: &Laying<'_>) -> EffectStat {
    let bonus = laying.int(&VENGEANCE_AURA.bonus_base_damage);
    let damage = if laying.on_caster {
        (bonus * (100 + laying.int(&VENGEANCE_AURA.self_multiplier))) / 100
    } else {
        bonus
    };
    EffectStat::of(StatDelta {
        damage_bp: percent_to_bp(damage as i16),
        ..StatDelta::ZERO
    })
}
